//! The inbox supplies live relationships for one operation. Revocation waits
//! for outstanding operations to finish or expire before changing those facts.
use super::*;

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

impl Permit {
    pub(super) fn author(&self) -> Result<String> {
        self.author.clone().ok_or(Error::Forbidden)
    }

    pub(super) fn opening(
        &self,
        repo: &impl Threads,
        scope: &Scope<'_>,
        command: &Command,
    ) -> Result<Thread> {
        if self.thread.version != 0
            || repo.thread(scope, &self.thread.id)?.is_some()
            || !matches!(
                (command, scope.profile.kind),
                (Command::Start(_), Kind::Guardian) | (Command::Teacher(_), Kind::Teacher)
            )
        {
            return Err(Error::Forbidden);
        }
        let row = Live {
            thread: self.thread.clone(),
            family: self.family,
            teaching: self.teaching,
            unread: false,
        };
        policy::allowed(scope, &row)?;
        Ok(row.thread)
    }
}

impl<'a, R: Threads> Conversations<'a, R> {
    /// Resolve contacts, active relationships and staff permissions at the inbox owner.
    pub fn authorize_thread(&self, key: &str, command: Option<&mut Command>) -> Result<Permit> {
        check_id(key)?;
        let mut author = None;
        let opening = if let Some(cmd) = command {
            cmd.validate()?;
            match &*cmd {
                Command::Start(Start { subject, .. })
                | Command::Teacher(TeacherStart { subject, .. }) => {
                    let people = self.participants(cmd)?;
                    let mut thread = self.new_thread(people, subject)?;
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
                let (row, _) = self.find(key)?;
                (row.thread, row.family, row.teaching)
            }
        };
        let available = self.destination_available(thread.destination)?;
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
            staff_availability: OnceCell::from(permit.available),
        })
    }

    pub(super) fn find(&self, key: &str) -> Result<(Live, Actions)> {
        check_id(key)?;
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
        let actions = policy::allowed(&self.scope, &row)?;
        Ok((row, actions))
    }
}
