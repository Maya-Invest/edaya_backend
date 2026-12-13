//! Family surveys, campaigns, responses and moderation.
use crate::domain::{feedback::*, *};
use crate::ports::{enrollment::Selections, people::Registry};

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Form(&'static str, &'a FormEdit),
    Campaign(&'static str, &'a RoundEdit),
    Submission(&'a Submission),
    Theme(&'a Theme),
}

pub trait Feedback: Registry + Selections {
    fn forms(&self) -> Result<Vec<Template>>;
    fn form(&self, id: &str) -> Result<Option<Template>>;
    fn save_form(&self, row: &Template) -> Result<()>;
    fn rounds(&self) -> Result<Vec<Round>>;
    fn round(&self, id: &str) -> Result<Option<Round>>;
    fn save_round(&self, row: &Round) -> Result<()>;
    fn targets(&self, campaign: &str) -> Result<Vec<Target>>;
    fn target(&self, id: &str) -> Result<Option<Target>>;
    fn save_theme(&self, t: &Target) -> Result<()>;
    fn slots(&self, campaign: &str, students: Option<&[StudentId]>) -> Result<Vec<Slot>>;
    fn slot(&self, id: &str, student: &StudentId) -> Result<Option<Slot>>;
    fn launch(&self, targets: &[Target], slots: &[Slot]) -> Result<()>;
    fn remove_pending(&self, campaign: &str) -> Result<()>;
    fn tally(&self, target: &str) -> Result<Count>;
    fn complete(&self, row: &Slot, response: &Response) -> Result<()>;
    fn answers(&self, target: &str) -> Result<Vec<(SubjectId, Answers)>>;
    fn comments(&self, p: &Profile, target: &Target, now: Instant) -> Result<Vec<Comment>>;
    fn snapshot(&self, target: &str) -> Result<Option<Snapshot>>;
    fn publish_result(&self, row: &Snapshot) -> Result<()>;
    fn purge_answers(&self, id: &str) -> Result<()>;
    fn prior(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Outcome>>;
    fn commit_feedback(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        outcome: &Outcome,
        id: &str,
        now: Instant,
    ) -> Result<()>;
    fn feedback_event(&self, campaign: &Campaign, event: &str, now: Instant) -> Result<()>;
}
