use crate::{Sql, Store, common::encode};
use edaya_school::domain::{
    academics::catalog::{Period, PeriodDefinition},
    *,
};

use edaya_school::domain::{
    academics::academic::Resource, enrollment::participation::Participation,
};
use edaya_school::ports::academics::CalendarWrites;

impl<D: Sql> CalendarWrites for Store<D> {
    fn write_year(&self, year: &AcademicYear) -> Result<()> {
        self.0.execute(
            "INSERT INTO years(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(year)?],
        )
    }
    fn write_period(&self, p: &Period) -> Result<()> {
        self.0.execute("INSERT INTO academic_periods(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(p)?])
    }
    fn write_definition(&self, d: &PeriodDefinition) -> Result<()> {
        self.0.execute("INSERT INTO period_definitions(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(d)?])
    }
    fn remove_entry(&self, r: Resource, id: &str) -> Result<()> {
        self.0.execute(
            match r {
                Resource::Year => "DELETE FROM years WHERE id=?",
                Resource::Period => "DELETE FROM academic_periods WHERE id=?",
                Resource::Definition => "DELETE FROM period_definitions WHERE id=?",
            },
            &[id],
        )
    }
    fn enrollments_in(
        &self,
        year: &YearId,
        period: Option<&str>,
    ) -> Result<Vec<(Enrollment, Participation)>> {
        self.query("SELECT json_array(json(e.doc),json(s.doc)) AS doc FROM subject_enrollments s
          JOIN enrollments e ON e.id=s.placement JOIN classes c ON c.id=e.class WHERE c.year=?1 AND s.doc->>'$.deletedAt' IS NULL
          AND (?2='' OR EXISTS(SELECT 1 FROM json_each(s.doc,'$.periods') WHERE value->>'$.periodId'=?2)) ORDER BY s.rowid",
          &[year.as_str(),period.unwrap_or_default()])
    }
    fn dependent(&self, r: Resource, id: &str) -> Result<bool> {
        let query=match r{
            Resource::Year=>"SELECT 'true' AS doc WHERE
              EXISTS(SELECT 1 FROM academic_periods WHERE year=?1) OR EXISTS(SELECT 1 FROM period_definitions WHERE year=?1)
              OR EXISTS(SELECT 1 FROM classes WHERE year=?1) OR EXISTS(SELECT 1 FROM subjects WHERE year=?1)
              OR EXISTS(SELECT 1 FROM teacher_assignments WHERE year=?1) OR EXISTS(SELECT 1 FROM staff_assignments WHERE year=?1)
              OR EXISTS(SELECT 1 FROM permission_manuals WHERE year=?1) OR EXISTS(SELECT 1 FROM teacher_absences WHERE year=?1) OR EXISTS(SELECT 1 FROM permission_defaults WHERE year=?1) OR EXISTS(SELECT 1 FROM permission_bindings WHERE year=?1) OR EXISTS(SELECT 1 FROM permission_assignments WHERE year=?1)
              OR EXISTS(SELECT 1 FROM report_modules WHERE doc->>'$.academicYearId'=?1)
              OR EXISTS(SELECT 1 FROM grade_levels g WHERE
                   EXISTS(SELECT 1 FROM json_each(g.doc,'$.gradingPolicies') p WHERE p.value->>'$.academicYearId'=?1)
                OR EXISTS(SELECT 1 FROM json_each(g.doc,'$.reportSettings') p WHERE p.value->>'$.academicYearId'=?1))
              OR EXISTS(SELECT 1 FROM calendar_events WHERE year=?1) OR EXISTS(SELECT 1 FROM dashboard_events WHERE year=?1) OR EXISTS(SELECT 1 FROM dashboard_dues WHERE year=?1)
              OR EXISTS(SELECT 1 FROM dashboard_receipts WHERE year=?1)
OR EXISTS(SELECT 1 FROM fee_catalog WHERE year=?1) OR EXISTS(SELECT 1 FROM fee_accounts WHERE year=?1)
OR EXISTS(SELECT 1 FROM teacher_annual_profiles WHERE year=?1) OR EXISTS(SELECT 1 FROM student_annual_profiles WHERE year=?1)
OR EXISTS(SELECT 1 FROM feedback_rounds WHERE doc->>'$.academicYearId'=?1)",
            Resource::Period=>"SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM dashboard_events WHERE period=?1)
              OR EXISTS(SELECT 1 FROM feedback_rounds WHERE doc->>'$.periodId'=?1)
OR EXISTS(SELECT 1 FROM assessment_events WHERE doc->>'$.periodId'=?1) OR EXISTS(SELECT 1 FROM dashboard_grading WHERE period=?1) OR EXISTS(SELECT 1 FROM dashboard_reports WHERE period=?1)
              OR EXISTS(SELECT 1 FROM subject_enrollments s,json_each(s.doc,'$.periods') w WHERE json_array_length(s.doc,'$.periods')>0 AND w.value->>'$.periodId'=?1)",
            Resource::Definition=>return Ok(false)
        };
        Ok(!self.0.documents(query, &[id])?.is_empty())
    }
}
