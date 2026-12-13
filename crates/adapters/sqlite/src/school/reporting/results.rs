use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ClassId, Error, GradeId, OfferingId, Result, StudentId, YearId};

use edaya_school::domain::{
    onboarding::curriculum::ReportModule,
    reporting::results::{History, Page, Report},
};
use edaya_school::ports::reporting::Results;

impl<D: Sql> Results for Store<D> {
    fn academic_version(&self, row: &Report) -> Result<String> {
        crate::school::reporting::reports::academic_version(row)
    }
    fn results_in_class(&self, id: &ClassId, periods: &[String]) -> Result<Vec<Report>> {
        self.query("SELECT doc FROM report_cards WHERE class=? AND period IN(SELECT value FROM json_each(?)) AND doc->>'$.status'='published' ORDER BY period,id",&[id.as_str(),&encode(&periods)?])
    }
    fn modules(&self, grade: &GradeId, year: &YearId) -> Result<Vec<ReportModule>> {
        self.query("SELECT doc FROM report_modules WHERE doc->>'$.gradeLevelId'=? AND doc->>'$.academicYearId'=? ORDER BY doc->>'$.order',id",&[grade.as_str(),year.as_str()])
    }
    fn reports_for(&self, student: &StudentId, period: &str) -> Result<Vec<Report>> {
        self.query(
            "SELECT doc FROM report_cards WHERE student=? AND period=?",
            &[student.as_str(), period],
        )
    }
    fn grades_page(&self, q: &Page, ids: &[String], labels: &[OfferingId]) -> Result<History> {
        let (date, id) = q
            .after
            .as_ref()
            .map(|(date, id)| (date.as_str(), id.as_str()))
            .unwrap_or_default();
        self.query(
            include_str!("sql/grades.sql"),
            &[
                q.student.as_str(),
                &encode(&ids)?,
                &encode(&labels)?,
                q.subject.as_deref().unwrap_or_default(),
                date,
                id,
                &(q.limit + 1).to_string(),
            ],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
}
