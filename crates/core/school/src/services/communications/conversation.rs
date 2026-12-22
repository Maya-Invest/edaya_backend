use crate::domain::access::authorization::{Actor, conversation as policy};
use crate::domain::{
    Assurance, ClassId, Error, Instant, Kind, Principal, Result, StudentId,
    communications::conversation::*,
};
use crate::ports::communications::Threads;
use crate::services::{Selection, current_session};
use std::cell::OnceCell;

pub struct Conversations<'a, R> {
    repo: &'a R,
    authority: Authority<'a>,
    scope: Scope<'a>,
    school: OnceCell<bool>,
}
enum Authority<'a> {
    Session(&'a Actor),
    Thread(&'a Permit),
}

/// A single operation's live relationship facts. Never persist these in the thread.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Permit {
    profile: crate::domain::Profile,
    now: Instant,
    school: bool,
    review: bool,
    reply: bool,
    family: bool,
    teaching: bool,
    available: bool,
    author: Option<String>,
    thread: Thread,
}

const UNAVAILABLE: &str = "School messaging is currently unavailable";
fn id(value: &str) -> Result<()> {
    if value.trim().is_empty() || value.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid conversation identifier"));
    }
    Ok(())
}
fn name(first: &str, last: &str) -> String {
    format!("{first} {last}").trim().into()
}
impl<'a, R: Threads> Conversations<'a, R> {
    pub fn open(repo: &'a R, actor: &'a Actor, now: Instant) -> Result<Self> {
        let p = actor.profile();
        let human = p.kind != Kind::Staff
            || repo
                .staff(&p.actor_id)?
                .is_some_and(|m| m.account_kind == "human");
        Ok(Self {
            repo,
            authority: Authority::Session(actor),
            scope: policy::scope(actor, human, now)?,
            school: OnceCell::new(),
        })
    }
    /// Resolve contacts, active relationships and staff permissions at the inbox owner.
    pub fn authorize_thread(&self, key: &str, command: Option<&mut Command>) -> Result<Permit> {
        id(key)?;
        let mut author = None;
        let opening = if let Some(cmd) = command {
            cmd.validate()?;
            match cmd {
                Command::Start(_) | Command::Teacher(_) => {
                    let people = self.prepare(cmd)?;
                    let subject = match cmd {
                        Command::Start(q) => &q.subject,
                        Command::Teacher(q) => &q.subject,
                        _ => return Err(Error::Forbidden),
                    };
                    let mut thread = self.create(people, subject)?;
                    thread.id = key.to_owned();
                    author = Some(self.author()?);
                    Some(thread)
                }
                Command::Reply(_) => {
                    author = Some(self.author()?);
                    None
                }
                Command::Resolve(_) => None,
            }
        } else {
            None
        };
        let (thread, family, teaching) = match opening {
            Some(t) => {
                let teaching = t.teacher_id.is_some();
                (t, true, teaching)
            }
            None => {
                let row = self.find(key)?;
                (row.thread, row.family, row.teaching)
            }
        };
        let available = thread.destination != Destination::School
            || self.scope.profile.kind != Kind::Guardian
            || self.staff_available()?;
        let mut profile = self.scope.profile.clone();
        profile.grants.clear();
        Ok(Permit {
            profile,
            now: self.scope.now,
            school: self.scope.school,
            review: self.scope.review,
            reply: self.scope.reply,
            family,
            teaching,
            available,
            author,
            thread,
        })
    }

    pub fn resume(repo: &'a R, permit: &'a Permit) -> Result<Self> {
        if permit.thread.id != repo.new_thread_id()
            || permit.thread.school_id != permit.profile.school_id
        {
            return Err(Error::Forbidden);
        }
        Ok(Self {
            repo,
            authority: Authority::Thread(permit),
            scope: Scope {
                profile: &permit.profile,
                now: permit.now,
                school: permit.school,
                review: permit.review,
                reply: permit.reply,
            },
            school: OnceCell::from(permit.available),
        })
    }

    fn staff_available(&self) -> Result<bool> {
        if let Some(value) = self.school.get() {
            return Ok(*value);
        }
        let mut available = false;
        for m in self.repo.members()? {
            if !m.is_active
                || m.school_id != self.scope.profile.school_id
                || m.account_kind != "human"
            {
                continue;
            }
            let Some(subject) = m.subject_id else {
                continue;
            };
            let principal = Principal {
                subject,
                assurance: Assurance::Verified,
                teacher_scope: None,
            };
            let selected = Selection {
                kind: Some(Kind::Staff),
                actor_id: Some(m.id),
                year: None,
            };
            let session = match current_session(
                self.repo,
                &m.school_id,
                &principal,
                selected,
                self.scope.now,
            ) {
                Ok(v) => v,
                Err(Error::Forbidden | Error::Unauthorized) => continue,
                Err(e) => return Err(e),
            };
            let scope = policy::scope(&session.actor, true, self.scope.now)?;
            if scope.school && scope.reply {
                available = true;
                break;
            }
        }
        let _ = self.school.set(available);
        Ok(available)
    }
    fn school_send(&self, destination: Destination) -> Result<()> {
        if destination == Destination::School
            && self.scope.profile.kind == Kind::Guardian
            && !self.staff_available()?
        {
            return Err(Error::Conflict(
                "SCHOOL_MESSAGES_UNAVAILABLE",
                UNAVAILABLE.into(),
            ));
        }
        Ok(())
    }
    fn summary(&self, row: Live) -> Result<Summary> {
        let mut actions = policy::allowed(&self.scope, &row)?;
        if row.thread.destination == Destination::School
            && self.scope.profile.kind == Kind::Guardian
            && !self.staff_available()?
        {
            actions.reply = false;
            actions.reason = Some(UNAVAILABLE)
        }
        Ok(Summary {
            thread: row.thread,
            unread: row.unread,
            allowed_actions: actions,
        })
    }
    fn find(&self, key: &str) -> Result<Live> {
        id(key)?;
        let mut row = self
            .repo
            .thread(&self.scope, key.trim())?
            .ok_or(Error::Forbidden)?;
        if let Authority::Thread(permit) = self.authority {
            // Concurrent replies may change version or unread state, never participants.
            let t = &row.thread;
            let bound = &permit.thread;
            if t.id != bound.id
                || t.destination != bound.destination
                || t.guardian_id != bound.guardian_id
                || t.teacher_id != bound.teacher_id
                || t.student_id != bound.student_id
                || t.assignment_ids != bound.assignment_ids
            {
                return Err(Error::Forbidden);
            }
            row.family = permit.family;
            row.teaching = permit.teaching;
        }
        policy::allowed(&self.scope, &row)?;
        Ok(row)
    }
    pub fn counts(&self) -> Result<Totals> {
        self.repo.thread_totals(&self.scope, &Query::default())
    }
    pub fn list(&self, mut q: Query) -> Result<Page> {
        let limit = q.limit.unwrap_or(25);
        q.search = q
            .search
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        if !(1..=100).contains(&limit)
            || q.search
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 200)
        {
            return Err(Error::Invalid("Invalid conversation query"));
        }
        let totals = self.repo.thread_totals(&self.scope, &q)?;
        let items = self
            .repo
            .threads(&self.scope, &q)?
            .into_iter()
            .map(|row| self.summary(row))
            .collect::<Result<Vec<_>>>()?;
        Ok(Page {
            items,
            total: totals.total,
            unread_count: totals.unread,
            limit,
            offset: q.offset,
        })
    }
    pub fn get(&self, q: DetailQuery) -> Result<Detail> {
        let limit = q.limit.unwrap_or(50);
        if !(1..=100).contains(&limit) || q.before_sequence == Some(0) {
            return Err(Error::Invalid("Invalid message range"));
        }
        let conversation = self.summary(self.find(&q.conversation_id)?)?;
        let mut messages =
            self.repo
                .notes(&conversation.thread.id, q.before_sequence, limit + 1)?;
        let has_more = messages.len() > limit as usize;
        if has_more {
            messages.remove(0);
        }
        Ok(Detail {
            conversation,
            messages,
            has_more,
        })
    }
    pub fn mark(&self, mut read: Read) -> Result<Read> {
        read.conversation_id = read.conversation_id.trim().into();
        let row = self.find(&read.conversation_id)?;
        row.thread.check_read(read.through_sequence)?;
        self.repo.mark(self.scope.profile, &read)?;
        Ok(read)
    }
    fn teachers(&self, student: Option<&StudentId>) -> Result<Vec<TeacherContact>> {
        let p = self.scope.profile;
        if p.kind != Kind::Guardian || !self.repo.family_active(&p.actor_id, student)? {
            return Err(Error::Forbidden);
        }
        let Some(student) = student else {
            return Ok(Vec::new());
        };
        id(student.as_str())?;
        let mut teachers: Vec<TeacherContact> = Vec::new();
        let Authority::Session(actor) = self.authority else {
            return Err(Error::Forbidden);
        };
        let published = if actor.year().is_none() {
            self.repo
                .school_years()?
                .into_iter()
                .find(|y| y.status == "published")
                .map(|y| y.id)
        } else {
            None
        };
        for a in self.repo.teaching_contacts(
            student,
            actor.year().or(published.as_ref()),
            None,
            None,
            self.scope.now,
        )? {
            let index = teachers
                .iter()
                .position(|t| t.teacher.id == a.teacher.id)
                .unwrap_or_else(|| {
                    teachers.push(TeacherContact {
                        teacher: a.teacher,
                        subjects: vec![],
                        assignment_ids: vec![],
                    });
                    teachers.len() - 1
                });
            let t = &mut teachers[index];
            if let Some(s) = a.subject
                && !t.subjects.contains(&s)
            {
                t.subjects.push(s)
            }
            t.assignment_ids.push(a.assignment);
        }
        teachers.sort_by_cached_key(|t| t.teacher.name.to_lowercase());
        Ok(teachers)
    }
    pub fn recipients(&self, q: RecipientsQuery) -> Result<Recipients> {
        let teachers = self.teachers(q.student_id.as_ref())?;
        Ok(Recipients {
            school_name: self.repo.school_info()?.name,
            school_available: self.staff_available()?,
            teachers,
        })
    }
    fn family(&self, student: &StudentId, class: &ClassId) -> Result<(Vec<String>, Vec<Contact>)> {
        let p = self.scope.profile;
        if p.kind != Kind::Teacher || self.repo.student(student)?.status != "active" {
            return Err(Error::Forbidden);
        }
        let assignments = self.repo.teaching_contacts(
            student,
            None,
            Some(class),
            Some(&p.actor_id),
            self.scope.now,
        )?;
        if assignments.is_empty() {
            return Err(Error::Forbidden);
        }
        let mut contacts = self.repo.family_contacts(student)?;
        contacts.sort_by_cached_key(|t| t.name.to_lowercase());
        Ok((
            assignments.into_iter().map(|a| a.assignment).collect(),
            contacts,
        ))
    }
    pub fn guardians(&self, q: FamilyQuery) -> Result<Vec<Contact>> {
        Ok(self.family(&q.student_id, &q.class_group_id)?.1)
    }
    fn author(&self) -> Result<String> {
        if let Authority::Thread(permit) = self.authority {
            return permit.author.clone().ok_or(Error::Forbidden);
        }
        let p = self.scope.profile;
        let key = &p.actor_id;
        Ok(match p.kind {
            Kind::Staff => {
                let m = self.repo.staff(key)?.ok_or(Error::Forbidden)?;
                name(&m.first_name, &m.last_name)
            }
            Kind::Guardian => {
                let m = self.repo.guardian(key)?;
                name(&m.first_name, &m.last_name)
            }
            Kind::Teacher => {
                let m = self
                    .repo
                    .teachers(Some(key))?
                    .pop()
                    .ok_or(Error::Forbidden)?;
                name(&m.first_name, &m.last_name)
            }
            _ => return Err(Error::Forbidden),
        })
    }
}
struct Participants {
    guardian: Contact,
    teacher: Option<Contact>,
    student: Option<StudentId>,
    assignments: Vec<String>,
}
impl<R: Threads> Conversations<'_, R> {
    fn prepare(&self, cmd: &Command) -> Result<Participants> {
        let p = self.scope.profile;
        match cmd {
            Command::Start(q) => {
                let available = self.teachers(q.student_id.as_ref())?;
                let teacher = q
                    .teacher_id
                    .as_ref()
                    .map(|id| {
                        available
                            .into_iter()
                            .find(|t| t.teacher.id == *id)
                            .ok_or(Error::Forbidden)
                    })
                    .transpose()?;
                let (teacher, assignments) = teacher
                    .map(|t| (Some(t.teacher), t.assignment_ids))
                    .unwrap_or_default();
                Ok(Participants {
                    guardian: Contact {
                        id: p.actor_id.clone(),
                        name: self.author()?,
                    },
                    teacher,
                    assignments,
                    student: q.student_id.clone(),
                })
            }
            Command::Teacher(q) => {
                let (assignments, guardians) = self.family(&q.student_id, &q.class_group_id)?;
                let guardian = guardians
                    .into_iter()
                    .find(|g| g.id == q.guardian_id)
                    .ok_or(Error::Forbidden)?;
                Ok(Participants {
                    guardian,
                    teacher: Some(Contact {
                        id: p.actor_id.clone(),
                        name: self.author()?,
                    }),
                    assignments,
                    student: Some(q.student_id.clone()),
                })
            }
            _ => Err(Error::Invalid("Invalid conversation start")),
        }
    }
    fn create(&self, people: Participants, subject: &str) -> Result<Thread> {
        let now = self.scope.now;
        let student_name = people
            .student
            .as_ref()
            .map(|id| {
                self.repo
                    .student(id)
                    .map(|s| name(&s.first_name, &s.last_name))
            })
            .transpose()?;
        let destination = if people.teacher.is_some() {
            Destination::Teacher
        } else {
            Destination::School
        };
        let (teacher_id, teacher_name) = people
            .teacher
            .map(|t| (Some(t.id), Some(t.name)))
            .unwrap_or_default();
        Ok(Thread {
            id: self.repo.new_thread_id(),
            school_id: self.scope.profile.school_id.clone(),
            guardian_id: people.guardian.id,
            destination,
            teacher_id,
            student_id: people.student,
            assignment_ids: people.assignments,
            subject: subject.into(),
            school_name: self.repo.school_info()?.name,
            guardian_name: people.guardian.name,
            teacher_name,
            student_name,
            status: State::AwaitingSchool,
            version: 0,
            last_sequence: 0,
            last_message: String::new(),
            created_at: now,
            updated_at: now,
            awaiting_since: now,
        })
    }
    fn replay(&self, cmd: &Command) -> Result<Option<Thread>> {
        self.repo
            .replay(self.scope.profile, cmd)?
            .map(|id| self.find(&id).map(|r| r.thread))
            .transpose()
    }
    pub fn execute(&self, mut command: Command) -> Result<Thread> {
        command.validate()?;
        let (mut row, text) = match &command {
            Command::Start(Start { subject, body, .. })
            | Command::Teacher(TeacherStart { subject, body, .. }) => {
                let thread = match self.authority {
                    Authority::Session(_) => {
                        let people = self.prepare(&command)?;
                        if let Some(saved) = self.replay(&command)? {
                            return Ok(saved);
                        }
                        self.create(people, subject)?
                    }
                    Authority::Thread(permit) => {
                        if let Some(saved) = self.replay(&command)? {
                            return Ok(saved);
                        }
                        let t = &permit.thread;
                        if t.version != 0
                            || self.repo.thread(&self.scope, &t.id)?.is_some()
                            || !matches!(
                                (&command, self.scope.profile.kind),
                                (Command::Start(_), Kind::Guardian)
                                    | (Command::Teacher(_), Kind::Teacher)
                            )
                        {
                            return Err(Error::Forbidden);
                        }
                        policy::allowed(
                            &self.scope,
                            &Live {
                                thread: t.clone(),
                                family: permit.family,
                                teaching: permit.teaching,
                                unread: false,
                            },
                        )?;
                        t.clone()
                    }
                };
                (thread, Some(body))
            }
            Command::Reply(Reply { change, .. }) | Command::Resolve(change) => {
                let live = self.find(&change.conversation_id)?;
                let actions = policy::allowed(&self.scope, &live)?;
                let text = match &command {
                    Command::Reply(q) if actions.reply => Some(&q.body),
                    Command::Resolve(_) if actions.resolve => None,
                    _ => return Err(Error::Forbidden),
                };
                if let Some(saved) = self.replay(&command)? {
                    return Ok(saved);
                }
                live.thread.expect_version(change.expected_version)?;
                (live.thread, text)
            }
        };
        let p = self.scope.profile;
        let note = if let Some(body) = text {
            self.school_send(row.destination)?;
            Some(row.append(
                self.repo.generate_id(),
                p,
                self.author()?,
                body,
                self.scope.now,
            ))
        } else {
            row.resolve(self.scope.now);
            None
        };
        self.repo.commit(p, &command, &row, note.as_ref())?;
        Ok(row)
    }
}
