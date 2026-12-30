//! Report dependencies of changes saved in the current School transaction.
use crate::{
    domain::{
        GradeId, Result, YearId,
        assessments::{Sheet, Stage},
        reporting::results::ReportChange,
    },
    ports::reporting::ReportInvalidation,
};

pub fn sheet_changed(repo: &impl ReportInvalidation, sheet: &Sheet) -> Result<()> {
    if sheet.marks_status == Stage::Submitted {
        repo.invalidate_reports(ReportChange::Submitted {
            period: &sheet.period_id,
            students: &sheet.marks_review.roster_student_ids,
        })?;
    }
    Ok(())
}

pub fn configuration_changed(
    repo: &impl ReportInvalidation,
    grade: &GradeId,
    year: &YearId,
) -> Result<()> {
    repo.invalidate_reports(ReportChange::Configuration { grade, year })
}
