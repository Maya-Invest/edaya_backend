//! Family surveys, campaigns, responses and moderation.
use crate::domain::{academics::teaching::Teacher, feedback::*, *};
use crate::ports::{enrollment::Selections, people::Registry};

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Form(&'static str, &'a FormEdit),
    Campaign(&'static str, &'a RoundEdit),
    Submission(&'a Submission),
    Theme(&'a Theme),
}

/// Campaign list data without drafts, private responses or snapshot payloads.
#[derive(serde::Deserialize)]
pub struct CampaignFacts {
    pub template_title: String,
    pub allow_comment: bool,
    pub targets: usize,
    pub slots: usize,
    pub completed: usize,
}

pub trait Feedback: Registry + Selections {
    fn forms(&self) -> Result<Vec<Template>>;
    fn form(&self, id: &str) -> Result<Option<Template>>;
    fn save_form(&self, row: &Template) -> Result<()>;
    fn rounds(&self) -> Result<Vec<Round>>;
    fn round(&self, id: &str) -> Result<Option<Round>>;
    fn save_round(&self, row: &Round) -> Result<()>;
    fn targets(&self, campaign: &str) -> Result<Vec<Target>>;
    /// A teacher filter selects campaigns, without narrowing their totals.
    fn campaign_facts(
        &self,
        campaigns: &[&str],
        teacher: Option<&ActorId>,
    ) -> Result<Vec<(String, CampaignFacts)>>;
    /// Include targets without slots and indicate whether a snapshot exists.
    fn target_tallies(&self, campaign: &str) -> Result<Vec<(Target, Count, bool)>>;
    fn evaluated_teachers(&self, ids: &[&ActorId]) -> Result<Vec<Teacher>>;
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
