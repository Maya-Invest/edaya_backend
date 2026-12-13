use crate::school::receipts::Receipt;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{
    academics::catalog::{Grade, GradeScale},
    *,
};

use edaya_school::domain::{
    academics::teaching::Subject, assessments::Mark, onboarding::curriculum::ReportModule,
};
use edaya_school::ports::assessments::{Edit, Grading};
use std::collections::HashMap;

fn key(p: &Profile, edit: Edit<'_>) -> Result<Receipt> {
    match edit {
        Edit::Scale(c) => Receipt::new(p, "configureGradeScale", &c.request_id, c),
        Edit::Policy(c) => Receipt::new(
            p,
            if c.scale_id.is_none() {
                "retryGrading"
            } else {
                "configureGrading"
            },
            &c.request_id,
            c,
        ),
        Edit::Report(c) => Receipt::new(
            p,
            if c.action.is_some() {
                "configureReportModules"
            } else {
                "configureReportSettings"
            },
            &c.request_id,
            c,
        ),
    }
}

impl<D: Sql> Grading for Store<D> {
    fn scales(&self) -> Result<Vec<GradeScale>> {
        self.query("SELECT doc FROM grade_scales ORDER BY rowid", &[])
    }
    fn store_scale(&self, s: &GradeScale, delete: bool) -> Result<()> {
        if delete {
            self.0
                .execute("DELETE FROM grade_scales WHERE id=?", &[&s.id])
        } else {
            self.0.execute("INSERT INTO grade_scales(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(s)?])
        }
    }
    fn previous_edit(&self, p: &Profile, edit: Edit<'_>) -> Result<Option<Option<GradeScale>>> {
        key(p, edit)?.read(self)
    }
    fn commit_edit(
        &self,
        p: &Profile,
        edit: Edit<'_>,
        deleted: Option<&GradeScale>,
        now: Instant,
    ) -> Result<()> {
        let id = match edit {
            Edit::Scale(c) => &c.id,
            Edit::Policy(c) => c.grade_level_id.as_str(),
            Edit::Report(c) => c.grade_level_id.as_str(),
        };
        key(p, edit)?.write(self, p, &deleted, id, now)
    }
    fn update_grade(&self, level: &Grade) -> Result<()> {
        self.0.execute(
            "UPDATE grade_levels SET doc=? WHERE id=?",
            &[&encode(level)?, level.id.as_str()],
        )?;
        let mut years = std::collections::HashSet::new();
        for p in &level.grading_policies {
            if years.insert(&p.academic_year_id) {
                let active = level
                    .policy(&p.academic_year_id)
                    .filter(|p| p.status.as_deref() == Some("failed"));
                self.track_failure(
                    edaya_school::domain::read_models::projections::Source::Grading(
                        level.id.clone(),
                        p.academic_year_id.clone(),
                    ),
                    active.and_then(|p| p.failure_code.as_deref()),
                    1,
                )?;
            }
        }
        Ok(())
    }
    fn report_modules(&self) -> Result<Vec<ReportModule>> {
        self.query(
            "SELECT doc FROM report_modules ORDER BY doc->>'$.order',id",
            &[],
        )
    }
    fn any_module(&self, id: &str) -> Result<Option<ReportModule>> {
        Ok(self
            .query("SELECT doc FROM report_modules WHERE id=?", &[id])?
            .pop())
    }
    fn save_module(&self, m: &ReportModule) -> Result<()> {
        self.0.execute("INSERT INTO report_modules(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(m)?])
    }
    fn delete_module(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM report_modules WHERE id=?", &[id])
    }
    fn save_curriculum_subject(&self, s: &Subject) -> Result<()> {
        self.0.execute(
            "INSERT INTO subjects(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(s)?],
        )
    }
    fn category_names(&self) -> Result<HashMap<String, String>> {
        Ok(self
            .query(
                "SELECT json_array(id,doc->>'$.name') AS doc FROM subject_categories",
                &[],
            )?
            .into_iter()
            .collect())
    }
    fn invalidate_drafts(&self, grade: &GradeId, year: &YearId) -> Result<()> {
        self.0.execute("UPDATE report_cards SET doc=json_remove(json_set(doc,'$.calculationStale',json('true'),'$.version',(doc->>'$.version')+1),'$.rank') WHERE doc->>'$.status'='draft' AND doc->>'$.gradeLevelId'=? AND doc->>'$.academicYearId'=?",&[grade.as_str(),year.as_str()])?;
        self.0.execute("UPDATE report_cards SET doc=json_remove(json_set(doc,'$.revisedDraft.calculationStale',json('true'),'$.revisedDraft.version',(doc->>'$.revisedDraft.version')+1),'$.revisedDraft.rank') WHERE doc->>'$.revisedDraft' IS NOT NULL AND doc->>'$.gradeLevelId'=? AND doc->>'$.academicYearId'=?",&[grade.as_str(),year.as_str()])
    }
    fn pending_reports(
        &self,
        grade: &GradeId,
        year: &YearId,
        revision: u32,
        annual: bool,
    ) -> Result<Vec<edaya_school::domain::reporting::results::Report>> {
        self.query("WITH candidates AS (SELECT id,doc,coalesce(doc->>'$.revisedDraft',doc) AS snapshot FROM report_cards
        WHERE doc->>'$.gradeLevelId'=?1 AND doc->>'$.academicYearId'=?2)
        SELECT doc FROM candidates WHERE (coalesce(snapshot->>'$.aggregation.source','')='report_cards')=cast(?3 AS INTEGER)
        AND (snapshot->>'$.gradingPolicyRevision' IS NOT cast(?4 AS INTEGER) OR snapshot->>'$.calculationStale')
        ORDER BY id LIMIT 5",&[grade.as_str(),year.as_str(),if annual{"1"}else{"0"},&revision.to_string()])
    }
    fn marks_page(
        &self,
        grade: &GradeId,
        year: &YearId,
        after: &str,
        limit: usize,
    ) -> Result<Vec<(Mark, f64)>> {
        self.query("SELECT json_array(json(r.doc),a.doc->>'$.maxScore') AS doc FROM assessment_results r JOIN assessment_events a ON a.id=r.assessment JOIN classes c ON a.class=c.id WHERE c.doc->>'$.gradeLevelId'=? AND c.year=? AND r.id>? ORDER BY r.id LIMIT ?",&[grade.as_str(),year.as_str(),after,&limit.to_string()])
    }
}
