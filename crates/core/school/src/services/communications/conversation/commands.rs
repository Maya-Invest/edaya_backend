//! Authorize before replay, then commit the thread and its note together.
use super::*;

impl<R: Threads> Conversations<'_, R> {
    pub fn mark(&self, mut read: Read) -> Result<Read> {
        read.conversation_id = read.conversation_id.trim().into();
        let (row, _) = self.find(&read.conversation_id)?;
        row.thread.check_read(read.through_sequence)?;
        self.repo.mark(self.scope.profile, &read)?;
        Ok(read)
    }

    fn replay(&self, cmd: &Command) -> Result<Option<Thread>> {
        self.repo
            .replay(self.scope.profile, cmd)?
            .map(|id| self.find(&id).map(|(row, _)| row.thread))
            .transpose()
    }

    pub fn execute(&self, mut command: Command) -> Result<Thread> {
        command.validate()?;
        let (mut row, text) = match &command {
            Command::Start(Start { subject, body, .. })
            | Command::Teacher(TeacherStart { subject, body, .. }) => {
                let thread = match self.authority {
                    Authority::Session(_) => {
                        let people = self.participants(&command)?;
                        if let Some(saved) = self.replay(&command)? {
                            return Ok(saved);
                        }
                        self.new_thread(people, subject)?
                    }
                    Authority::Thread(permit) => {
                        if let Some(saved) = self.replay(&command)? {
                            return Ok(saved);
                        }
                        permit.opening(self.repo, &self.scope, &command)?
                    }
                };
                (thread, Some(body))
            }
            Command::Reply(Reply { change, .. }) | Command::Resolve(change) => {
                let (live, actions) = self.find(&change.conversation_id)?;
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
            if !self.destination_available(row.destination)? {
                return Err(Error::Conflict(
                    "SCHOOL_MESSAGES_UNAVAILABLE",
                    UNAVAILABLE.into(),
                ));
            }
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
