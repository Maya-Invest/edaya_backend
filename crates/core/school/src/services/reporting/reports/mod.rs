use crate::domain::access::authorization::Actor;
use crate::domain::read_models::directory;
use crate::domain::{
    academics::catalog::Period,
    assessments::{Calculation, Stage, conflict, required},
    reporting::results::*,
    *,
};
use crate::ports::reporting::{Command, Reports};
use crate::services::reporting::results::Sources;
use crate::services::reporting::results::{EvaluationSet, group_at_end};

const GENERATE: &str = "REPORT_CARD_GENERATE";
const PUBLISH: &str = "REPORT_CARD_PUBLISH";

mod generation;
mod publication;
mod queries;

pub use generation::{build, generate, rank};
use generation::{pending, submitted, unsubmitted, updating};
pub use publication::{comment, publish};
use queries::visible;
pub use queries::{Roster, list, period, roster};

pub fn published_count(repo: &impl Reports, actor: &Actor, school: &SchoolId) -> Result<usize> {
    if &actor.profile().school_id != school {
        return Err(Error::Forbidden);
    }
    Ok(list(repo, actor)?
        .iter()
        .filter(|row| row.published())
        .count())
}
