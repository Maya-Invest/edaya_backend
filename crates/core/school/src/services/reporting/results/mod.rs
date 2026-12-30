use crate::domain::access::authorization::Actor;
use crate::domain::{
    academics::catalog::Period,
    assessments::{self as grades, Calculation, Stage},
    enrollment::participation::day_start,
    reporting::results::*,
    *,
};
use crate::ports::reporting::Results;
use crate::{
    ports::timetable::LessonScope,
    services::{assessments as exams, school_life::register},
};

mod evaluations;
mod family;
mod occurrences;
mod sources;

pub use crate::domain::reporting::results::{EvaluationSet, MarkPage, PeriodResults, Sources};
pub use family::{family, subject_marks};
pub use occurrences::{Occurrence, occurrence};
pub use sources::group_at_end;

pub type Chapter = (Option<String>, Option<bool>, Option<String>);

pub fn history(repo: &impl Results, actor: &Actor, q: &Page) -> Result<History> {
    register::student_access(repo, actor, &q.student, q.limit)?;
    let visible = exams::accessible(repo, actor, &["GRADE_READ"])?;
    let program = repo.program(actor.year())?;
    let classes = repo.classes()?;
    let mut labels = vec![];
    for offer in &program.offerings {
        if let Some(class) = classes.iter().find(|c| c.id == offer.class_group_id)
            && actor.class_visible(class)
        {
            labels.push(offer.id.clone())
        }
    }
    repo.grades_page(
        q,
        &visible.into_iter().map(|s| s.id).collect::<Vec<_>>(),
        &labels,
    )
}
