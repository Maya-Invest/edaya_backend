use crate::{Sql, Store, common::digest, common::encode};
use edaya_school::domain::{
    ClassId, Error, Instant, LessonId, OfferingId, Profile, Result, SheetId, Student, StudentId,
};

use edaya_school::domain::school_life::attendance::*;
use edaya_school::ports::school_life::Attendance;

fn scope(profile: &Profile, action: Action, cmd: &Submit) -> Result<String> {
    digest(&(
        &profile.school_id,
        profile.kind,
        &profile.actor_id,
        &profile.subject_id,
        action.command(),
        &cmd.request_id,
    ))
}

impl<D: Sql> Attendance for Store<D> {
    fn lesson(&self, id: &LessonId) -> Result<Lesson> {
        self.one("SELECT json_set(l.doc,'$.subjectId',o.subject) AS doc FROM lessons l JOIN class_subjects o ON l.class=o.class AND l.doc->>'$.classSubjectId'=o.id WHERE l.id=?",id.as_str())
    }
    fn sheet(&self, id: &SheetId) -> Result<Option<Sheet>> {
        Ok(self
            .query(
                "SELECT doc FROM attendance_sheets WHERE id=?",
                &[id.as_str()],
            )?
            .pop())
    }
    fn daily_sheets(&self, id: &ClassId) -> Result<Vec<Sheet>> {
        self.query(
            "SELECT doc FROM attendance_sheets WHERE class=? AND kind='daily' ORDER BY day DESC",
            &[id.as_str()],
        )
    }
    fn participants(
        &self,
        class: &ClassId,
        at: Instant,
        offering: Option<&OfferingId>,
    ) -> Result<Vec<StudentId>> {
        let at = at.to_rfc3339();
        // An old, closed placement still participates on the date it was effective.
        let query = "SELECT DISTINCT json_quote(e.student) AS doc FROM enrollments e
           WHERE e.class=? AND julianday(json_extract(e.doc,'$.enrolledAt'))<=julianday(?)
           AND (e.status='active' OR julianday(json_extract(e.doc,'$.endedAt'))>julianday(?))";
        if let Some(id) = offering {
            self.query(&format!("{query} AND EXISTS (
                SELECT 1 FROM subject_enrollments p WHERE p.placement=e.id AND p.offering=?4
                AND p.doc->>'$.deletedAt' IS NULL AND julianday(p.doc->>'$.enrolledAt')<=julianday(?2)
                AND (p.doc->>'$.endedAt' IS NULL OR julianday(p.doc->>'$.endedAt')>julianday(?2))
                AND (p.doc->>'$.scope'='annual' OR EXISTS (
                    SELECT 1 FROM json_each(p.doc,'$.periods') t WHERE julianday(t.value->>'$.activatedAt')<=julianday(?2)
                    AND julianday(t.value->>'$.startsAt')<=julianday(?2) AND julianday(t.value->>'$.endsAt')>julianday(?2)))
            ) ORDER BY e.student"),&[class.as_str(),&at,&at,id.as_str()])
        } else {
            self.query(query, &[class.as_str(), &at, &at])
        }
    }
    fn students(&self, ids: &[StudentId]) -> Result<Vec<Student>> {
        self.query("SELECT s.doc AS doc FROM json_each(?) j JOIN students s ON s.id=j.value ORDER BY j.key",&[&encode(&ids)?])
    }
    fn records(&self, id: &SheetId) -> Result<Vec<Record>> {
        self.query(
            "SELECT json_set(m.doc,'$.teacherExplanation',json_extract(h.payload,'$.teacherExplanation'),
                 '$.departedAt',(SELECT payload->>'$.departedAt' FROM mark_history WHERE mark=m.id AND action='departure' LIMIT 1),
                 '$.workflowVersion',coalesce(h.version,0)) AS doc FROM attendance_marks m
                 LEFT JOIN mark_history h ON m.id=h.mark AND h.version=(SELECT max(v.version) FROM mark_history v WHERE v.mark=m.id)
                 WHERE m.sheet=? ORDER BY m.rowid",
            &[id.as_str()],
        )
    }
    fn receipt(&self, p: &Profile, action: Action, cmd: &Submit) -> Result<Option<Sheet>> {
        let row: Option<(String, String)> = self
            .query(
                "SELECT json_array(digest,result) AS doc FROM command_receipts WHERE scope=?",
                &[&scope(p, action, cmd)?],
            )?
            .pop();
        match row {
            None => Ok(None),
            Some((hash, _)) if hash != digest(cmd)? => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, json)) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|_| Error::Storage),
        }
    }
    fn save(&self, p: &Profile, action: Action, cmd: &Submit, sheet: &Sheet) -> Result<()> {
        let key = scope(p, action, cmd)?;
        let doc = encode(sheet)?;
        self.0.execute("INSERT INTO attendance_sheets(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&doc])?;
        self.0.execute(
            "INSERT INTO command_receipts(scope,digest,result) VALUES (?,?,?)",
            &[&key, &digest(cmd)?, &doc],
        )?;
        self.0.execute(
            "INSERT INTO command_audit(scope,action,actor,resource,recorded_at) VALUES(?,?,?,?,?)",
            &[
                &key,
                action.command(),
                p.actor_id.as_str(),
                sheet.id.as_str(),
                &sheet.updated_at.to_rfc3339(),
            ],
        )?;
        if sheet.submitted() {
            let records = sheet
                .draft_entries
                .iter()
                .map(|entry| Record {
                    id: uuid::Uuid::new_v4().to_string(),
                    school_id: sheet.school_id.clone(),
                    sheet_id: sheet.id.clone(),
                    entry: entry.clone(),
                    justification_status: "none".to_owned(),
                    created_by: p.actor_id.clone(),
                    created_at: sheet.updated_at,
                    updated_at: sheet.updated_at,
                    review: Review::default(),
                    departed_at: None,
                    workflow_version: 1,
                })
                .collect::<Vec<_>>();
            let batch = encode(&records)?;
            self.0.execute(
                "INSERT INTO attendance_marks(doc) SELECT json_remove(value,'$.teacherExplanation','$.workflowVersion','$.departedAt')
                 FROM json_each(?)", &[&batch])?;
            self.0.execute(
                "INSERT INTO mark_history(mark,version,action,subject,recorded_at,payload)
                 SELECT m.id,1,'initial_submission',?,json_extract(m.doc,'$.createdAt'),
                   json_object('original',json(m.doc),'teacherExplanation',json_extract(j.value,'$.teacherExplanation'))
                 FROM json_each(?) j JOIN attendance_marks m ON m.id=json_extract(j.value,'$.id')",
                &[p.subject_id.as_str(),&batch])?;
            self.0.execute("INSERT INTO command_outbox(scope,event,resource) VALUES(?,'attendance.recorded',?)",&[&key,sheet.id.as_str()])?;
        }
        Ok(())
    }
}
