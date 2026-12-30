//! Resolve contacts and current family, teaching and Staff relationships.
use super::*;
use crate::domain::{Assurance, ClassId, Principal, StudentId};
use crate::services::{Selection, current_session};

fn name(first: &str, last: &str) -> String {
    format!("{first} {last}").trim().into()
}

pub(super) struct Participants {
    guardian: Contact,
    teacher: Option<Contact>,
    student: Option<StudentId>,
    assignments: Vec<String>,
}

impl<R: Threads> Conversations<'_, R> {
    pub(super) fn destination_available(&self, destination: Destination) -> Result<bool> {
        Ok(destination != Destination::School
            || self.scope.profile.kind != Kind::Guardian
            || self.staff_available()?)
    }

    fn staff_available(&self) -> Result<bool> {
        if let Some(value) = self.staff_availability.get() {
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
        let _ = self.staff_availability.set(available);
        Ok(available)
    }

    fn teachers(&self, student: Option<&StudentId>) -> Result<Vec<TeacherContact>> {
        let p = self.scope.profile;
        if p.kind != Kind::Guardian || !self.repo.family_active(&p.actor_id, student)? {
            return Err(Error::Forbidden);
        }
        let Some(student) = student else {
            return Ok(Vec::new());
        };
        check_id(student.as_str())?;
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

    pub(super) fn author(&self) -> Result<String> {
        if let Authority::Thread(permit) = self.authority {
            return permit.author();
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

    pub(super) fn participants(&self, cmd: &Command) -> Result<Participants> {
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

    pub(super) fn new_thread(&self, people: Participants, subject: &str) -> Result<Thread> {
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
}
