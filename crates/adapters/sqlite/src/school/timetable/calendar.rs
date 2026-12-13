use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ActorId, Instant, LessonId, Result, StudentId, YearId};

use edaya_school::domain::{
    read_models::home::Event,
    timetable::calendar::{Dates, LessonSession, Summary},
};
use edaya_school::ports::timetable::{Calendar, LessonScope, StudentMark};

fn has_notes(note: Option<String>) -> bool {
    let Some(note) = note.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if !note.starts_with("{\"edayaLogbook\":") {
        return true;
    }
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(note) else {
        return true;
    };
    let n = &doc["edayaLogbook"];
    let present = |s: &serde_json::Value| s.as_str().is_some_and(|s| !s.trim().is_empty());
    ["content", "homework", "familySummary"]
        .into_iter()
        .any(|k| present(&n[k]))
        || n["objectives"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(present))
}

impl<D: Sql> Calendar for Store<D> {
    fn sessions(
        &self,
        scope: &LessonScope,
        range: Option<(Instant, Instant)>,
    ) -> Result<Vec<LessonSession>> {
        let classes = encode(&scope.classes)?;
        let subjects = encode(&scope.subjects)?;
        let lessons = encode(&scope.lessons)?;
        let Some((from, to)) = range else {
            return self.query(
                "SELECT doc FROM lessons WHERE class IN (SELECT value FROM json_each(?1))
                OR doc->>'$.classSubjectId' IN (SELECT value FROM json_each(?2))
                OR id IN (SELECT value FROM json_each(?3))
                ORDER BY julianday(doc->>'$.startsAt'),id",
                &[&classes, &subjects, &lessons],
            );
        };
        self.query("SELECT doc FROM lessons WHERE
            (class IN (SELECT value FROM json_each(?1))
             OR doc->>'$.classSubjectId' IN (SELECT value FROM json_each(?2))
             OR id IN (SELECT value FROM json_each(?3)))
             AND julianday(doc->>'$.startsAt')>=julianday(?4) AND julianday(doc->>'$.startsAt')<julianday(?5)
             ORDER BY julianday(doc->>'$.startsAt'),id",
            &[&classes,&subjects,&lessons,&from.to_rfc3339(),&to.to_rfc3339()])
    }
    fn family_lessons(&self, guardian: &ActorId, year: &YearId) -> Result<Vec<LessonSession>> {
        self.query("SELECT json_remove(l.doc,'$.sessionNote') AS doc FROM lessons l JOIN classes c ON l.class=c.id
           WHERE c.year=?2 AND EXISTS(SELECT 1 FROM enrollments e
           JOIN guardian_links g ON g.student=e.student
           JOIN participation_windows w ON w.placement=e.id AND w.offering=l.doc->>'$.classSubjectId'
           WHERE e.class=c.id AND g.guardian=?1 AND w.starts<=julianday(l.doc->>'$.startsAt') AND w.ends>julianday(l.doc->>'$.startsAt')
           AND julianday(e.doc->>'$.enrolledAt')<=julianday(l.doc->>'$.startsAt') AND
           (e.status='active' OR julianday(e.doc->>'$.endedAt')>julianday(l.doc->>'$.startsAt')))
           ORDER BY julianday(l.doc->>'$.startsAt'),l.id",&[guardian.as_str(),year.as_str()])
    }
    fn assessments_in(
        &self,
        scope: &LessonScope,
        (from, to): (Instant, Instant),
    ) -> Result<Vec<Event>> {
        self.query("WITH selected AS (
            SELECT a.id,a.class,a.doc,coalesce(a.doc->>'$.startsAt',l.doc->>'$.startsAt') AS first,
                coalesce(a.doc->>'$.endsAt',l.doc->>'$.endsAt') AS last,
                CASE WHEN a.doc->>'$.startsAt' IS NULL THEN l.id END AS lesson
            FROM assessment_events a LEFT JOIN lessons l ON l.id=a.doc->>'$.lessonSessionId' AND l.class=a.class
            WHERE (a.class IN (SELECT value FROM json_each(?1)) OR a.doc->>'$.classSubjectId' IN (SELECT value FROM json_each(?2)))
            AND coalesce(a.doc->>'$.kind','')<>'homework' AND a.doc->>'$.dueAt' IS NULL)
            SELECT json_object('id',id,'assessmentId',id,'kind','assessment','classGroupId',class,
                'classSubjectId',doc->>'$.classSubjectId','lessonSessionId',lesson,'title',doc->>'$.title',
                'startsAt',first,'endsAt',last) AS doc FROM selected
            WHERE julianday(first)<julianday(?4) AND julianday(last)>julianday(?3) ORDER BY first,id",
            &[&encode(&scope.classes)?,&encode(&scope.subjects)?,&from.to_rfc3339(),&to.to_rfc3339()])
    }
    fn lesson_states(&self, ids: &[LessonId]) -> Result<Vec<(LessonId, bool, bool)>> {
        let values:Vec<(LessonId,i64,Option<String>,i64)>=self.query("SELECT json_array(l.id,coalesce(s.doc->>'$.status'='submitted',0),l.doc->>'$.sessionNote',EXISTS(SELECT 1 FROM class_subject_progress p WHERE p.lesson=l.id)) AS doc
            FROM lessons l LEFT JOIN attendance_sheets s ON s.id='lesson:'||l.id WHERE l.id IN (SELECT value FROM json_each(?))",&[&encode(&ids)?])?;
        Ok(values
            .into_iter()
            .map(|(id, lock, note, records)| (id, lock == 1, records == 1 || has_notes(note)))
            .collect())
    }
    fn student_marks(
        &self,
        student: &StudentId,
        year: &YearId,
        dates: Dates,
        lessons: &[LessonId],
    ) -> Result<Vec<StudentMark>> {
        let (a, b) = dates.utc()?;
        let marks:Vec<(String,Instant,Option<LessonId>,Summary)>=self.query(
            "SELECT json_array(m.id,s.day,s.doc->>'$.lessonSessionId',json_object(
              'status',m.doc->>'$.status','justificationStatus',m.doc->>'$.justificationStatus','reason',m.doc->>'$.reason')) AS doc
              FROM attendance_marks m JOIN attendance_sheets s ON s.id=m.sheet JOIN classes c ON c.id=s.class
              WHERE m.student=?1 AND c.year=?2 AND
              ((s.kind='daily' AND julianday(s.day)>=julianday(?3) AND julianday(s.day)<julianday(?4)
               AND EXISTS (SELECT 1 FROM enrollments e WHERE e.student=?1 AND e.class=c.id))
              OR (s.kind='lesson' AND s.doc->>'$.lessonSessionId' IN (SELECT value FROM json_each(?5))))",
              &[student.as_str(),year.as_str(),&a.to_rfc3339(),&b.to_rfc3339(),&encode(&lessons)?])?;
        Ok(marks
            .into_iter()
            .map(|(id, date, lesson, summary)| StudentMark {
                id,
                date,
                lesson,
                summary,
            })
            .collect())
    }
    fn conflict(&self, row: &LessonSession) -> Result<bool> {
        Ok(!self.0.documents("SELECT id AS doc FROM lessons WHERE id<>?1 AND coalesce(doc->>'$.status','pending')<>'cancelled'
          AND julianday(doc->>'$.startsAt')<julianday(?3) AND julianday(doc->>'$.endsAt')>julianday(?2)
          AND (class=?4 OR EXISTS (SELECT 1 FROM json_each(lessons.doc,'$.timetableTeacherIds') WHERE value IN (SELECT value FROM json_each(?5))))
          UNION ALL SELECT id AS doc FROM assessment_events WHERE class=?4 AND doc->>'$.kind'<>'homework'
          AND julianday(doc->>'$.startsAt')<julianday(?3) AND julianday(doc->>'$.endsAt')>julianday(?2) LIMIT 1",
          &[row.id.as_str(),&row.starts_at.to_rfc3339(),&row.ends_at.to_rfc3339(),row.class_group_id.as_str(),&encode(&row.timetable_teacher_ids)?])?.is_empty())
    }
    fn save_session(
        &self,
        row: &LessonSession,
        sheet: Option<&edaya_school::domain::school_life::attendance::Sheet>,
    ) -> Result<()> {
        if let Some(sheet) = sheet {
            self.0.execute("INSERT INTO attendance_sheets(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(sheet)?])?;
        }
        self.0.execute(
            "UPDATE lessons SET doc=? WHERE id=?",
            &[&encode(row)?, row.id.as_str()],
        )
    }
}
