//! Results, rankings, report cards and publication.
use crate::{
    domain::{
        academics::catalog::Period,
        onboarding::curriculum::ReportModule,
        reporting::results::{Attendance, Comments, History, Page, Publish, Report},
        *,
    },
    ports::{assessments::Assessments, enrollment::Rosters, school_life::Register},
};

/// Apply School's checked draft changes in the source transaction.
pub trait ReportInvalidation {
    fn invalidate_reports(&self, change: reporting::results::ReportChange<'_>) -> Result<()>;
}

pub trait Results: Assessments + Register {
    fn academic_version(&self, row: &Report) -> Result<String>;
    fn results_in_class(&self, id: &ClassId, periods: &[String]) -> Result<Vec<Report>>;
    fn modules(&self, grade: &GradeId, year: &YearId) -> Result<Vec<ReportModule>>;
    fn reports_for(&self, student: &StudentId, period: &str) -> Result<Vec<Report>>;
    fn grades_page(&self, q: &Page, ids: &[String], labels: &[OfferingId]) -> Result<History>;
}

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Comment(&'a Comments),
    Publish(&'a Publish),
}

pub trait Reports: Results + Rosters {
    fn report(&self, id: &str) -> Result<Option<Report>>;
    fn report_rows(&self, classes: &[ClassId], period: Option<&str>) -> Result<Vec<Report>>;
    /// Rank the active revision in its own class while the publication remains in its original class.
    fn ranking_rows(&self, class: &ClassId, period: Option<&str>) -> Result<Vec<Report>>;
    fn store_report(&self, value: &Report) -> Result<()>;
    fn report_attendance(&self, student: &StudentId, periods: &[Period]) -> Result<Attendance>;
    fn prior_report_command(&self, p: &Profile, c: Command<'_>) -> Result<Option<String>>;
    fn record_report_command(
        &self,
        p: &Profile,
        c: Command<'_>,
        id: &str,
        issue: bool,
        now: Instant,
    ) -> Result<()>;
}
