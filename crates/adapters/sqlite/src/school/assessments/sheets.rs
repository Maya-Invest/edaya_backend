use crate::school::receipts::Receipt;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ClassId, Error, Instant, Profile, Result, StudentId, YearId};

use edaya_school::domain::assessments::*;
use edaya_school::ports::assessments::{Assessments, Command};

fn key(p: &Profile, cmd: Command<'_>) -> Result<Receipt> {
    match cmd {
        Command::Single(c, compliance) => Receipt::new(
            p,
            if compliance {
                "recordAssessmentResultCompliance"
            } else {
                "recordAssessmentResult"
            },
            &c.request_id,
            c,
        ),
        Command::Batch(c) => Receipt::new(p, "recordAssessmentResults", &c.request_id, c),
        Command::Submit(c) => Receipt::new(p, "submitAssessmentMarks", &c.request_id, c),
        Command::Request(c) => Receipt::new(
            p,
            if c.correction_id.is_some() {
                "reviseAssessmentMarksCorrection"
            } else {
                "requestAssessmentMarksCorrection"
            },
            &c.request_id,
            c,
        ),
        Command::Decide(action, c) => Receipt::new(p, action.key(), &c.request_id, c),
    }
}

impl<D: Sql> Store<D> {
    fn clear_grading(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM grade_scores WHERE assessment=?", &[id])?;
        self.0
            .execute("DELETE FROM dashboard_grading WHERE assessment=?", &[id])?;
        self.0.execute(
            "DELETE FROM dashboard_events WHERE id=? AND kind='exam'",
            &[id],
        )?;
        self.0
            .execute("DELETE FROM family_marks WHERE assessment=?", &[id])
    }
}

impl<D: Sql> Assessments for Store<D> {
    fn assessment(&self, id: &str) -> Result<Option<Sheet>> {
        Ok(self
            .query("SELECT doc FROM assessment_events WHERE id=?", &[id])?
            .pop())
    }
    fn evaluations(&self, classes: &[ClassId]) -> Result<Vec<Sheet>> {
        self.query("SELECT doc FROM assessment_events WHERE class IN(SELECT value FROM json_each(?)) ORDER BY id",&[&encode(&classes)?])
    }
    fn assessment_results(&self, ids: &[String]) -> Result<Vec<Mark>> {
        self.query("SELECT doc FROM assessment_results WHERE assessment IN(SELECT value FROM json_each(?)) ORDER BY id",&[&encode(&ids)?])
    }
    fn results_by_id(&self, ids: &[String]) -> Result<Vec<Mark>> {
        self.query("SELECT doc FROM assessment_results WHERE id IN(SELECT value FROM json_each(?)) ORDER BY id",&[&encode(&ids)?])
    }
    fn store_assessment(&self, row: &Sheet) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO reminder_changes(event,resource)
          SELECT 'assessment.due_soon',?1 WHERE NOT EXISTS (SELECT 1 FROM assessment_events WHERE id=?1
             AND doc->>'$.kind' IS ?2->>'$.kind' AND doc->>'$.dueAt' IS ?2->>'$.dueAt' AND doc->>'$.completedAt' IS ?2->>'$.completedAt')",&[&row.id,&encode(row)?])?;
        self.0.execute("INSERT INTO assessment_events(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn project_grading(&self, row: &Sheet, year: &YearId, roster: &[StudentId]) -> Result<()> {
        self.clear_grading(&row.id)?;
        if let Some(day) = row.due_at.or(row.starts_at) {
            self.0.execute("INSERT INTO dashboard_events(id,year,period,day,title,kind) VALUES(?,?,?,?,?,'exam')",&[&row.id,year.as_str(),&row.period_id,&day.date_naive().to_string(),&row.title])?;
        }
        self.0.execute("INSERT INTO dashboard_grading(assessment,period,class,student,completed)
 SELECT ?1,?2,?3,j.value,EXISTS(SELECT 1 FROM assessment_results r WHERE r.assessment=?1 AND r.student=j.value
 AND (r.doc->>'$.score' IS NOT NULL OR r.doc->>'$.designation' IN ('absent','exempt'))) FROM json_each(?4) j",
 &[&row.id,&row.period_id,row.class_group_id.as_str(),&encode(&roster)?])?;
        if row.marks_status == Stage::Submitted {
            let mut affected:Vec<edaya_school::domain::reporting::results::Report>=self.query("SELECT doc FROM report_cards WHERE (period=?1 OR EXISTS(SELECT 1 FROM json_each(doc,'$.aggregation.sourcePeriodIds') WHERE value=?1)) AND student IN(SELECT value FROM json_each(?2)) AND (doc->>'$.status'='draft' OR doc->>'$.revisedDraft' IS NOT NULL)",&[&row.period_id,&encode(&roster)?])?;
            for report in &mut affected {
                if report.invalidate()? {
                    edaya_school::ports::reporting::Reports::store_report(self, report)?;
                }
            }
            self.0.execute("INSERT INTO family_marks(assessment,student,year) SELECT assessment,student,?2 FROM assessment_results WHERE assessment=?1",&[&row.id,year.as_str()])?;
            self.0.execute("INSERT INTO grade_scores(assessment,student,score,max_score,coefficient)
 SELECT r.assessment,r.student,r.doc->>'$.score',s.doc->>'$.maxScore',s.doc->>'$.coefficient'
 FROM assessment_results r JOIN assessment_events s ON r.assessment=s.id WHERE s.id=? AND r.doc->>'$.score' IS NOT NULL",&[&row.id])?
        }
        Ok(())
    }
    fn delete_assessment(&self, id: &str) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO reminder_changes(event,resource) VALUES('assessment.due_soon',?)",&[id])?;
        if !self
            .0
            .documents(
                "SELECT id AS doc FROM staff_assignments WHERE assessment=?1 UNION ALL SELECT id AS doc FROM resource_allocations WHERE assessment=?1 LIMIT 1",
                &[id],
            )?
            .is_empty()
        {
            return Err(Error::Forbidden);
        }
        self.clear_grading(id)?;
        self.0
            .execute("DELETE FROM assessment_events WHERE id=?", &[id])
    }
    fn store_result(&self, row: &Mark) -> Result<()> {
        self.0.execute("INSERT INTO assessment_results(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn grade_published(&self, period: &str, assessment: &str, student: &StudentId) -> Result<bool> {
        Ok(!self.0.documents("SELECT d.id AS doc FROM dashboard_reports d LEFT JOIN report_cards r ON r.id=d.id
          WHERE d.student=?1 AND d.published=1 AND ((r.id IS NULL AND d.period=?2) OR
          EXISTS(SELECT 1 FROM json_each(r.doc,'$.sourceMarks') m WHERE m.value->>'$.assessmentId'=?3)) LIMIT 1",&[student.as_str(),period,assessment])?.is_empty())
    }
    fn grade_correction(&self, id: &str) -> Result<Option<Correction>> {
        Ok(self
            .query("SELECT doc FROM marks_corrections WHERE id=?", &[id])?
            .pop())
    }
    fn grade_corrections(&self, sheets: &[String]) -> Result<Vec<Correction>> {
        self.query("SELECT doc FROM marks_corrections WHERE assessment IN (SELECT value FROM json_each(?)) ORDER BY doc->>'$.createdAt',id",&[&encode(&sheets)?])
    }
    fn store_grade_correction(&self, row: &Correction) -> Result<()> {
        self.0.execute("INSERT INTO marks_corrections(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn grade_replay(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Vec<String>>> {
        key(p, cmd)?.read(self)
    }
    fn grade_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        ids: &[String],
        now: Instant,
    ) -> Result<()> {
        let receipt = key(p, cmd)?;
        let id = ids.first().ok_or(Error::Storage)?;
        receipt.write(self, p, &ids, id, now)?;
        match cmd {
            Command::Submit(_) => receipt.event(self, "assessment.result_recorded", id),
            Command::Request(_) => receipt.event(self, "assessment.correction_requested", id),
            Command::Decide(action, _) if action != Action::Withdraw => {
                receipt.event(self, action.key(), id)?;
                if action == Action::Approve {
                    receipt.event(self, "assessment.result_corrected", id)?
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
    fn conflict_in_class(&self, row: &Sheet) -> Result<bool> {
        let start = row.starts_at.ok_or(Error::Storage)?.to_rfc3339();
        let end = row.ends_at.ok_or(Error::Storage)?.to_rfc3339();
        Ok(!self.0.documents("SELECT id AS doc FROM lessons WHERE class=?1 AND doc->>'$.status'<>'cancelled'
 AND julianday(doc->>'$.startsAt')<julianday(?3) AND julianday(doc->>'$.endsAt')>julianday(?2)
 UNION ALL SELECT id AS doc FROM assessment_events WHERE class=?1 AND id<>?4
 AND julianday(doc->>'$.startsAt')<julianday(?3) AND julianday(doc->>'$.endsAt')>julianday(?2) LIMIT 1",
 &[row.class_group_id.as_str(),&start,&end,&row.id])?.is_empty())
    }
}
