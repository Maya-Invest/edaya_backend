//! Review and revision of attendance, incident, logbook and report records.
use crate::domain::reporting::results;
use crate::domain::{corrections::*, school_life::attendance::Record, *};
use crate::ports::school_life::Incidents;

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Submit(&'a Request),
    Decide(Action, &'a Decide),
}

#[derive(Clone, Copy)]
pub enum MarkCommand<'a> {
    Arrival(&'a Checkpoint),
    Departure(&'a Checkpoint),
    Correct(&'a EditMark),
}

pub trait Corrections: Incidents {
    fn comment_record(&self, id: &str) -> Result<results::Report>;
    fn feedback(&self, id: &str, visible_only: bool) -> Result<Option<results::Report>>;
    fn feedback_history(&self, id: &str) -> Result<Vec<FeedbackEvent>>;
    fn visible_report(&self, mut report: results::Report) -> Result<results::Report> {
        if let Some(snapshot) = self.feedback(&report.id, true)? {
            report.apply_feedback(&snapshot)
        }
        Ok(report)
    }
    fn publication_pending(&self, id: &str) -> Result<bool>;
    fn request_replacement(
        &self,
        report: &results::Report,
        issuance: &str,
        now: Instant,
    ) -> Result<()>;

    fn correction(&self, id: &str) -> Result<Option<(Correction, Snapshot)>>;
    fn corrections_for(&self, workflow: &str, id: &str) -> Result<Vec<Correction>>;
    fn review_queue(&self, workflow: &str, classes: &[ClassId]) -> Result<Vec<Correction>>;
    fn save_correction(&self, row: &Correction, snapshot: &Snapshot) -> Result<()>;
    fn correction_receipt(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Correction>>;
    fn correction_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        row: &Correction,
        now: Instant,
    ) -> Result<()>;
    fn mark(&self, id: &str) -> Result<Record>;
    fn mark_history(&self, id: &str) -> Result<Vec<MarkEvent>>;
    fn update_mark(&self, mark: &Record, event: &MarkEvent, version: u32) -> Result<()>;
    fn mark_receipt(&self, p: &Profile, cmd: MarkCommand<'_>) -> Result<Option<MarkResult>>;
    fn mark_commit(
        &self,
        p: &Profile,
        cmd: MarkCommand<'_>,
        result: &MarkResult,
        now: Instant,
    ) -> Result<()>;
}
