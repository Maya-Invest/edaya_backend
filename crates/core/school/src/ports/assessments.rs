//! Assessment sheets, marks, validation and grading policy.
use crate::domain::reporting::results;
use crate::{
    domain::{
        academics::{
            catalog::{Grade, GradeScale},
            teaching::Subject,
        },
        assessments::{
            Action, Batch, Correction, Decide, Mark, Request, Sheet, Single, Submit,
            grading::{PolicyEdit, ReportEdit, ScaleEdit},
        },
        onboarding::curriculum::ReportModule,
        *,
    },
    ports::{people::Registry, reporting::Reports, timetable::Calendar},
};

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Single(&'a Single, bool),
    Batch(&'a Batch),
    Submit(&'a Submit),
    Request(&'a Request),
    Decide(Action, &'a Decide),
}

pub trait Assessments: Calendar + Registry {
    fn assessment(&self, id: &str) -> Result<Option<Sheet>>;
    fn evaluations(&self, classes: &[ClassId]) -> Result<Vec<Sheet>>;
    fn assessment_results(&self, ids: &[String]) -> Result<Vec<Mark>>;
    fn results_by_id(&self, ids: &[String]) -> Result<Vec<Mark>>;
    fn store_assessment(&self, row: &Sheet) -> Result<()>;
    fn project_grading(&self, row: &Sheet, year: &YearId, roster: &[StudentId]) -> Result<()>;
    fn delete_assessment(&self, id: &str) -> Result<()>;
    fn store_result(&self, row: &Mark) -> Result<()>;
    fn grade_published(&self, period: &str, assessment: &str, student: &StudentId) -> Result<bool>;
    fn grade_correction(&self, id: &str) -> Result<Option<Correction>>;
    fn grade_corrections(&self, sheets: &[String]) -> Result<Vec<Correction>>;
    fn store_grade_correction(&self, row: &Correction) -> Result<()>;
    fn grade_replay(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Vec<String>>>;
    fn grade_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        ids: &[String],
        now: Instant,
    ) -> Result<()>;
    fn conflict_in_class(&self, row: &Sheet) -> Result<bool>;
}

use std::collections::HashMap;

#[derive(Clone, Copy)]
pub enum Edit<'a> {
    Scale(&'a ScaleEdit),
    Policy(&'a PolicyEdit),
    Report(&'a ReportEdit),
}

pub trait Grading: Reports {
    fn scales(&self) -> Result<Vec<GradeScale>>;
    fn store_scale(&self, s: &GradeScale, delete: bool) -> Result<()>;
    fn previous_edit(&self, p: &Profile, edit: Edit<'_>) -> Result<Option<Option<GradeScale>>>;
    fn commit_edit(
        &self,
        p: &Profile,
        edit: Edit<'_>,
        deleted: Option<&GradeScale>,
        now: Instant,
    ) -> Result<()>;
    fn update_grade(&self, level: &Grade) -> Result<()>;
    fn any_module(&self, id: &str) -> Result<Option<ReportModule>>;
    fn report_modules(&self) -> Result<Vec<ReportModule>>;
    fn save_module(&self, m: &ReportModule) -> Result<()>;
    fn delete_module(&self, id: &str) -> Result<()>;
    fn save_curriculum_subject(&self, subject: &Subject) -> Result<()>;
    fn category_names(&self) -> Result<HashMap<String, String>>;
    fn invalidate_drafts(&self, grade: &GradeId, year: &YearId) -> Result<()>;
    fn pending_reports(
        &self,
        grade: &GradeId,
        year: &YearId,
        revision: u32,
        annual: bool,
    ) -> Result<Vec<results::Report>>;
    fn marks_page(
        &self,
        grade: &GradeId,
        year: &YearId,
        after: &str,
        limit: usize,
    ) -> Result<Vec<(Mark, f64)>>;
}
