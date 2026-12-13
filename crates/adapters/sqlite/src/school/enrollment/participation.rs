use crate::{Sql, Store, common::digest, common::encode};
use edaya_school::domain::{
    ClassId, Enrollment, EnrollmentId, Error, Instant, OfferingId, Profile, Result, StudentId,
};

use edaya_school::domain::enrollment::participation::*;
use edaya_school::ports::enrollment::Subjects;

impl<D: Sql> Subjects for Store<D> {
    fn offerings(&self, class: &ClassId) -> Result<Vec<Offering>> {
        self.query("SELECT json_object('id',c.id,'subjectId',s.id,'name',s.doc->>'$.name',
            'isOptional',json(CASE WHEN s.doc->>'$.isOptional' THEN 'true' ELSE 'false' END),
            'isOffered',json(CASE WHEN coalesce(c.doc->>'$.isOffered',1) THEN 'true' ELSE 'false' END),
            'gradeLevelId',s.doc->>'$.gradeLevelId','academicYearId',s.doc->>'$.academicYearId',
            'schoolId',s.doc->>'$.schoolId') AS doc FROM class_subjects c JOIN subjects s ON c.subject=s.id
            WHERE c.class=? ORDER BY c.rowid",&[class.as_str()])
    }
    fn selections(&self, placement: &EnrollmentId) -> Result<Vec<Participation>> {
        self.query(
            "SELECT doc FROM subject_enrollments WHERE placement=? ORDER BY rowid",
            &[placement.as_str()],
        )
    }
    fn next_selection_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
    fn save_selection(&self, row: &Participation) -> Result<()> {
        self.0.execute("INSERT INTO subject_enrollments(doc) VALUES (?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])?;
        self.0.execute("UPDATE class_subjects SET doc=json_set(doc,'$.participationRevision',coalesce(doc->>'$.participationRevision',0)+1) WHERE id=?",&[row.class_subject_id.as_str()])
    }
}
use edaya_school::ports::enrollment::Selections;

fn key(p: &Profile, cmd: &Manage) -> Result<String> {
    digest(&(
        &p.school_id,
        p.kind,
        &p.actor_id,
        &p.subject_id,
        "manageStudentSubjectEnrollments",
        &cmd.request_id,
    ))
}

impl<D: Sql> Selections for Store<D> {
    fn selection_result(&self, p: &Profile, cmd: &Manage) -> Result<Option<Outcome>> {
        let result: Option<(String, Outcome)> = self
            .query(
                "SELECT json_array(digest,json(result)) AS doc FROM command_receipts WHERE scope=?",
                &[&key(p, cmd)?],
            )?
            .pop();
        match result {
            Some((hash, _)) if hash != digest(cmd)? => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, value)) => Ok(Some(value)),
            None => Ok(None),
        }
    }
    fn commit_selection(&self, p: &Profile, cmd: &Manage, outcome: &Outcome) -> Result<()> {
        self.0.execute(
            "INSERT INTO command_receipts(scope,digest,result) VALUES(?,?,?)",
            &[&key(p, cmd)?, &digest(cmd)?, &encode(outcome)?],
        )
    }
    fn erase_selection(&self, row: &Participation) -> Result<()> {
        self.0
            .execute("DELETE FROM subject_enrollments WHERE id=?", &[&row.id])?;
        self.0.execute("UPDATE class_subjects SET doc=json_set(doc,'$.participationRevision',coalesce(doc->>'$.participationRevision',0)+1) WHERE id=?",&[row.class_subject_id.as_str()])
    }
    fn offering_selections(&self, ids: &[OfferingId]) -> Result<Vec<(Enrollment, Participation)>> {
        self.query("SELECT json_array(json(e.doc),json(p.doc)) AS doc FROM subject_enrollments p JOIN enrollments e ON e.id=p.placement JOIN class_subjects c ON c.id=p.offering AND c.class=e.class WHERE c.id IN(SELECT value FROM json_each(?)) ORDER BY p.id",&[&encode(&ids)?])
    }
    fn selection_dependencies(&self, offering: &OfferingId, student: &StudentId) -> Result<bool> {
        // Both IDs are strings. Strip l.id's column affinity to allow a seek
        // on the JSON expression for each lesson in this offering.
        Ok(!self.0.documents("SELECT '1' AS doc WHERE EXISTS(SELECT 1 FROM lessons l CROSS JOIN attendance_sheets s ON s.doc->>'$.lessonSessionId'=+l.id
            WHERE l.doc->>'$.classSubjectId'=?1 AND (
                EXISTS(SELECT 1 FROM attendance_marks m WHERE m.sheet=s.id AND m.student=?2)
                OR EXISTS(SELECT 1 FROM json_each(s.doc,'$.draftEntries') WHERE value->>'$.studentId'=?2)
                OR (s.doc->>'$.status'='submitted' AND ?2 IN (SELECT value FROM json_each(s.doc,'$.rosterStudentIds')))))
            OR EXISTS(SELECT 1 FROM assessment_results r JOIN assessment_events e ON e.id=r.assessment WHERE e.doc->>'$.classSubjectId'=?1 AND r.student=?2)
            OR EXISTS(SELECT 1 FROM assessment_events a WHERE a.doc->>'$.classSubjectId'=?1 AND a.doc->>'$.marksStatus'<>'draft' AND ?2 IN(SELECT value FROM json_each(a.doc,'$.marksReview.rosterStudentIds')))",&[offering.as_str(),student.as_str()])?.is_empty())
    }
    fn draft_times(&self, offering: &OfferingId) -> Result<Vec<(String, Instant)>> {
        self.query("WITH drafts AS (SELECT a.id,coalesce(a.doc->>'$.dueAt',a.doc->>'$.startsAt',l.doc->>'$.startsAt') AS at FROM assessment_events a LEFT JOIN lessons l ON a.doc->>'$.lessonSessionId'=l.id WHERE a.doc->>'$.classSubjectId'=? AND a.doc->>'$.marksStatus'='draft') SELECT json_array(id,at) AS doc FROM drafts WHERE at IS NOT NULL",&[offering.as_str()])
    }
    fn invalidate_draft(&self, id: &str) -> Result<()> {
        self.0.execute("UPDATE assessment_events SET doc=json_set(doc,'$.marksRevision',coalesce(doc->>'$.marksRevision',0)+1) WHERE id=?",&[id])
    }
}
