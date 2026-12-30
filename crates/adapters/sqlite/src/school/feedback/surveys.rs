use crate::{Sql, Store, common::encode};
use edaya_school::domain::{
    ActorId, Error, Instant, Profile, Result, StudentId, SubjectId, academics::teaching::Teacher,
};

use crate::school::receipts::Receipt as Replay;
use edaya_school::domain::feedback::*;
use edaya_school::ports::feedback::{CampaignFacts, Command, Feedback};

// Bound each JSON array of campaign or distinct teacher IDs.
const READ_BATCH: usize = 100;

fn replay(p: &Profile, cmd: Command<'_>) -> Result<Replay> {
    match cmd {
        Command::Form(name, q) => Replay::new(p, name, &q.request_id, q),
        Command::Campaign(name, q) => Replay::new(p, name, &q.request_id, q),
        Command::Submission(q) => Replay::new(p, "submitFamilyFeedbackResponse", &q.request_id, q),
        Command::Theme(q) => Replay::new(p, "saveFamilyFeedbackThemeDraft", &q.request_id, q),
    }
}

impl<D: Sql> Feedback for Store<D> {
    fn forms(&self) -> Result<Vec<Template>> {
        self.query("SELECT doc FROM feedback_forms", &[])
    }
    fn form(&self, id: &str) -> Result<Option<Template>> {
        Ok(self
            .query("SELECT doc FROM feedback_forms WHERE id=?", &[id])?
            .pop())
    }
    fn save_form(&self, row: &Template) -> Result<()> {
        self.0.execute("INSERT INTO feedback_forms(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn rounds(&self) -> Result<Vec<Round>> {
        self.query(
            "SELECT doc FROM feedback_rounds ORDER BY doc->>'$.createdAt' DESC,id DESC",
            &[],
        )
    }
    fn round(&self, id: &str) -> Result<Option<Round>> {
        Ok(self
            .query("SELECT doc FROM feedback_rounds WHERE id=?", &[id])?
            .pop())
    }
    fn save_round(&self, row: &Round) -> Result<()> {
        self.0.execute("INSERT INTO feedback_rounds(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn targets(&self, campaign: &str) -> Result<Vec<Target>> {
        self.query(
            "SELECT doc FROM feedback_targets WHERE campaign=? ORDER BY rowid",
            &[campaign],
        )
    }
    fn campaign_facts(
        &self,
        campaigns: &[&str],
        teacher: Option<&ActorId>,
    ) -> Result<Vec<(String, CampaignFacts)>> {
        let mut facts = Vec::new();
        for batch in campaigns.chunks(READ_BATCH) {
            facts.extend(self.query::<(String, CampaignFacts)>(
                "SELECT json_array(c.id, json_object(
                    'template_title',f.doc->>'$.title',
                    'allow_comment',json(f.doc->'$.allowComment'),
                    'targets',count(DISTINCT t.rowid),
                    'slots',count(s.rowid),
                    'completed',count(s.doc->>'$.completedAt'))) AS doc
                 FROM feedback_rounds c
                 JOIN feedback_forms f ON f.id=c.template
                 LEFT JOIN feedback_targets t ON t.campaign=c.id
                 LEFT JOIN feedback_slots s ON s.target=t.id
                 WHERE c.id IN (SELECT value FROM json_each(?1))
                 GROUP BY c.rowid HAVING ?2='' OR max((t.doc->>'$.teacherId')=?2)",
                &[&encode(&batch)?, teacher.map_or("", ActorId::as_str)],
            )?);
        }
        Ok(facts)
    }
    fn target_tallies(&self, campaign: &str) -> Result<Vec<(Target, Count, bool)>> {
        // One row per target, even before any slot is assigned. Both the response
        // per slot and snapshot per target are unique, so joins preserve counts.
        self.query(
            "SELECT json_array(json(t.doc),
                json_object('eligibleSlotCount',count(s.rowid),
                            'completedSlotCount',count(s.doc->>'$.completedAt'),
                            'commentCount',count(r.doc->>'$.comment')),
                json(iif(p.target IS NULL,'false','true'))) AS doc
             FROM feedback_targets t
             LEFT JOIN feedback_snapshots p ON p.target=t.id
             LEFT JOIN feedback_slots s ON s.target=t.id
             LEFT JOIN feedback_responses r ON r.slot=s.id
             WHERE t.campaign=? GROUP BY t.rowid ORDER BY t.rowid",
            &[campaign],
        )
    }
    fn evaluated_teachers(&self, ids: &[&ActorId]) -> Result<Vec<Teacher>> {
        let mut teachers = Vec::new();
        for batch in ids.chunks(READ_BATCH) {
            teachers.extend(self.query::<Teacher>(
                "SELECT doc FROM teachers WHERE id IN (SELECT value FROM json_each(?))",
                &[&encode(&batch)?],
            )?);
        }
        Ok(teachers)
    }
    fn target(&self, id: &str) -> Result<Option<Target>> {
        Ok(self
            .query("SELECT doc FROM feedback_targets WHERE id=?", &[id])?
            .pop())
    }
    fn save_theme(&self, t: &Target) -> Result<()> {
        self.0.execute(
            "UPDATE feedback_targets SET doc=? WHERE id=?",
            &[&encode(t)?, &t.id],
        )
    }
    fn slots(&self, campaign: &str, students: Option<&[StudentId]>) -> Result<Vec<Slot>> {
        if let Some(ids) = students {
            self.query("SELECT doc FROM feedback_slots WHERE campaign=? AND student IN (SELECT value FROM json_each(?)) ORDER BY rowid",&[campaign,&encode(&ids)?])
        } else {
            self.query(
                "SELECT doc FROM feedback_slots WHERE campaign=? ORDER BY rowid",
                &[campaign],
            )
        }
    }
    fn slot(&self, id: &str, student: &StudentId) -> Result<Option<Slot>> {
        Ok(self
            .query(
                "SELECT doc FROM feedback_slots WHERE target=? AND student=?",
                &[id, student.as_str()],
            )?
            .pop())
    }
    fn launch(&self, targets: &[Target], slots: &[Slot]) -> Result<()> {
        for rows in targets.chunks(60) {
            self.0.execute(
                "INSERT INTO feedback_targets(doc) SELECT value FROM json_each(?)",
                &[&encode(&rows)?],
            )?;
        }
        for rows in slots.chunks(200) {
            self.0.execute(
                "INSERT INTO feedback_slots(doc) SELECT value FROM json_each(?)",
                &[&encode(&rows)?],
            )?;
        }
        let id = &targets.first().ok_or(Error::Storage)?.campaign_id;
        self.0.execute("INSERT INTO family_feedback_open(id,student,class) SELECT s.id,s.student,t.class FROM feedback_slots s JOIN feedback_targets t ON t.id=s.target WHERE s.campaign=?",&[id])
    }
    fn remove_pending(&self, campaign: &str) -> Result<()> {
        self.0.execute("DELETE FROM family_feedback_open WHERE id IN(SELECT id FROM feedback_slots WHERE campaign=?)",&[campaign])
    }
    fn tally(&self, target: &str) -> Result<Count> {
        self.query("SELECT json_object('eligibleSlotCount',count(*),'completedSlotCount',count(s.doc->>'$.completedAt'),'commentCount',count(r.doc->>'$.comment')) AS doc FROM feedback_slots s LEFT JOIN feedback_responses r ON r.slot=s.id WHERE s.target=?",&[target])?.pop().ok_or(Error::Storage)
    }
    fn complete(&self, row: &Slot, response: &Response) -> Result<()> {
        self.0.execute(
            "UPDATE feedback_slots SET doc=? WHERE id=? AND doc->>'$.completedAt' IS NULL",
            &[&encode(row)?, &row.id],
        )?;
        self.0.execute(
            "INSERT INTO feedback_responses(doc) VALUES(?)",
            &[&encode(response)?],
        )?;
        self.0
            .execute("DELETE FROM family_feedback_open WHERE id=?", &[&row.id])
    }
    fn answers(&self, target: &str) -> Result<Vec<(SubjectId, Answers)>> {
        self.query("SELECT json_array(g.doc->>'$.subjectId',json(r.doc->'$.answers')) AS doc FROM feedback_responses r JOIN feedback_slots s ON s.id=r.slot JOIN guardians g ON g.id=s.doc->>'$.completingGuardianId' WHERE r.target=? AND length(g.doc->>'$.subjectId')>0",&[target])
    }
    fn comments(&self, p: &Profile, target: &Target, now: Instant) -> Result<Vec<Comment>> {
        self.0.execute(
            "INSERT INTO feedback_comment_audit(actor,subject,target,recorded) VALUES(?,?,?,?)",
            &[
                p.actor_id.as_str(),
                p.subject_id.as_str(),
                &target.id,
                &now.to_rfc3339(),
            ],
        )?;
        self.query("SELECT json_object('id',doc->>'$.id','comment',doc->>'$.comment','createdAt',doc->>'$.createdAt') AS doc FROM feedback_responses WHERE target=? AND length(doc->>'$.comment')>0 ORDER BY rowid",&[&target.id])
    }
    fn snapshot(&self, target: &str) -> Result<Option<Snapshot>> {
        Ok(self
            .query(
                "SELECT doc FROM feedback_snapshots WHERE target=?",
                &[target],
            )?
            .pop())
    }
    fn publish_result(&self, row: &Snapshot) -> Result<()> {
        self.0.execute(
            "INSERT INTO feedback_snapshots(doc) VALUES(?)",
            &[&encode(row)?],
        )
    }
    fn purge_answers(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM feedback_responses WHERE target IN(SELECT id FROM feedback_targets WHERE campaign=?)",&[id])?;
        self.0.execute("UPDATE feedback_slots SET doc=json_remove(doc,'$.completingGuardianId') WHERE campaign=? AND doc->>'$.completingGuardianId' IS NOT NULL",&[id])
    }
    fn prior(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Outcome>> {
        replay(p, cmd)?.read(self)
    }
    fn commit_feedback(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        outcome: &Outcome,
        id: &str,
        now: Instant,
    ) -> Result<()> {
        replay(p, cmd)?.write(self, p, outcome, id, now)
    }
    fn feedback_event(&self, c: &Campaign, event: &str, now: Instant) -> Result<()> {
        self.0.execute("INSERT INTO feedback_outbox(campaign,event,recorded) VALUES(?,?,?) ON CONFLICT(campaign,event) DO NOTHING",&[&c.id,event,&now.to_rfc3339()])
    }
}
