use crate::{Sql, Store, common::digest, common::encode};
use edaya_school::domain::{
    AcademicSubjectId, Error, Instant, LessonId, OfferingId, Profile, Result, SchoolId,
};

use edaya_school::domain::{academics::teaching::ClassSubject, school_life::logbook::*};
use edaya_school::ports::school_life::{Logbook, LogbookCommand as Command};

fn keys(p: &Profile, input: Command<'_>) -> Result<(String, String)> {
    let (name, id, hash) = match input {
        Command::Save(c) => ("saveTeacherLogbook", &c.request_id, digest(c)?),
        Command::Validate(c) => ("validateTeacherLogbook", &c.request_id, digest(c)?),
    };
    Ok((
        digest(&(&p.school_id, p.kind, &p.actor_id, &p.subject_id, name, id))?,
        hash,
    ))
}

impl<D: Sql> Logbook for Store<D> {
    fn matters(&self, subjects: &[AcademicSubjectId]) -> Result<Vec<Matter>> {
        self.query("SELECT doc FROM subject_matters WHERE doc->>'$.subjectId' IN (SELECT value FROM json_each(?)) ORDER BY rowid",&[&encode(&subjects)?])
    }
    fn chapter(&self, id: &str) -> Result<Option<Matter>> {
        Ok(self
            .query("SELECT doc FROM subject_matters WHERE id=?", &[id])?
            .pop())
    }
    fn store_chapter(&self, row: &Matter) -> Result<()> {
        self.0.execute("INSERT INTO subject_matters(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn remove_chapter(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM subject_matters WHERE id=?", &[id])
    }
    fn chapter_links(&self, offerings: &[OfferingId]) -> Result<Vec<ChapterLink>> {
        self.query("SELECT doc FROM class_subject_matters WHERE doc->>'$.classSubjectId' IN (SELECT value FROM json_each(?)) ORDER BY rowid",&[&encode(&offerings)?])
    }
    fn chapter_link(&self, id: &str) -> Result<Option<ChapterLink>> {
        Ok(self
            .query("SELECT doc FROM class_subject_matters WHERE id=?", &[id])?
            .pop())
    }
    fn store_linked_chapter(&self, row: &ChapterLink) -> Result<()> {
        self.0.execute("INSERT INTO class_subject_matters(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn unlink_chapter(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM class_subject_matters WHERE id=?", &[id])
    }
    fn store_offering(&self, row: &ClassSubject) -> Result<()> {
        self.0.execute(
            "UPDATE class_subjects SET doc=? WHERE id=?",
            &[&encode(row)?, row.id.as_str()],
        )
    }
    fn progress(&self, lessons: &[LessonId]) -> Result<Vec<Entry>> {
        self.query("SELECT doc FROM class_subject_progress WHERE lesson IN (SELECT value FROM json_each(?)) ORDER BY id",&[&encode(&lessons)?])
    }
    fn chapter_events(&self, link: &str) -> Result<Vec<(Instant, Option<bool>)>> {
        self.query("SELECT json_array(l.doc->>'$.startsAt',p.doc->'$.completed') AS doc FROM class_subject_progress p JOIN lessons l ON l.id=p.lesson WHERE p.link=?",&[link])
    }
    fn store_progress(&self, row: &Entry) -> Result<()> {
        self.0.execute("INSERT INTO class_subject_progress(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn remove_progress(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM class_subject_progress WHERE id=?", &[id])
    }
    fn logbook_state(&self, id: &LessonId) -> Result<Option<State>> {
        Ok(self
            .query(
                "SELECT doc FROM teacher_workflow_states WHERE workflow='logbook' AND target=?",
                &[id.as_str()],
            )?
            .pop())
    }
    fn store_state(&self, row: &State) -> Result<()> {
        self.0.execute("INSERT INTO teacher_workflow_states(doc) VALUES(?) ON CONFLICT(workflow,target) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn logbook_replay(&self, p: &Profile, input: Command<'_>) -> Result<Option<Vec<State>>> {
        let (key, hash) = keys(p, input)?;
        let result: Option<(String, Vec<State>)> = self
            .query(
                "SELECT json_array(digest,json(result)) AS doc FROM command_receipts WHERE scope=?",
                &[&key],
            )?
            .pop();
        match result {
            Some((saved, _)) if saved != hash => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, states)) => Ok(Some(states)),
            None => Ok(None),
        }
    }
    fn logbook_commit(&self, p: &Profile, input: Command<'_>, states: &[State]) -> Result<()> {
        let (key, hash) = keys(p, input)?;
        self.0.execute(
            "INSERT INTO command_receipts(scope,digest,result) VALUES(?,?,?)",
            &[&key, &hash, &encode(&states)?],
        )
    }
    fn summary_page(
        &self,
        school: &SchoolId,
        q: &PageQuery,
        before: Option<(Instant, LessonId)>,
    ) -> Result<Vec<Summary>> {
        let blank = " \t\n\r\u{000b}\u{000c}\u{0085}\u{00a0}\u{1680}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
        let offering = q.class_subject_id.as_str();
        let class = q.class_group_id.as_str();
        let school = school.as_str();
        match before {
            None => self.query(
                concat!(
                    include_str!("sql/logbook.sql"),
                    " ORDER BY starts DESC,id DESC LIMIT 31"
                ),
                &[blank, offering, class, school, &q.view],
            ),
            Some((at, id)) => self.query(
                concat!(
                    include_str!("sql/logbook.sql"),
                    " AND starts<=?6 AND (starts,id)<(?6,?7) ORDER BY starts DESC,id DESC LIMIT 31"
                ),
                &[
                    blank,
                    offering,
                    class,
                    school,
                    &q.view,
                    &at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    id.as_str(),
                ],
            ),
        }
    }
}
