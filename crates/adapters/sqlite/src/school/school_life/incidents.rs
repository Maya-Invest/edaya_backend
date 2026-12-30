use crate::school::receipts::Receipt;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ActorId, ClassId, Instant, Profile, Result};

use edaya_school::domain::school_life::incidents::*;
use edaya_school::ports::school_life::{IncidentCommand as Command, Incidents};

fn key(p: &Profile, cmd: Command<'_>) -> Result<Receipt> {
    match cmd {
        Command::Edit(c) => Receipt::new(p, "editTeacherIncident", &c.request_id, c),
        Command::Takeover(c) => Receipt::new(p, "takeOverTeacherIncident", &c.request_id, c),
        Command::Follow(c) => Receipt::new(p, "appendIncidentFollowUp", &c.request_id, c),
    }
}

impl<D: Sql> Incidents for Store<D> {
    fn incident(&self, id: &str) -> Result<Option<Incident>> {
        Ok(self
            .query("SELECT doc FROM incidents WHERE id=?", &[id])?
            .pop())
    }
    fn incident_rows(
        &self,
        classes: &[ClassId],
        include_unassigned: bool,
        id: Option<&str>,
    ) -> Result<Vec<Incident>> {
        let classes = encode(&classes)?;
        let global = if include_unassigned { "1" } else { "0" };
        match id {
            Some(id) => self.query(
                concat!(include_str!("sql/visible_incidents.sql"), " AND id=?3"),
                &[&classes, global, id],
            ),
            None => self.query(
                concat!(include_str!("sql/visible_incidents.sql"), " ORDER BY id"),
                &[&classes, global],
            ),
        }
    }
    fn store_incident(&self, row: &Incident) -> Result<()> {
        self.0.execute(
            "INSERT INTO incidents(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(row)?],
        )?;
        self.0.execute("INSERT INTO dashboard_incidents(id,class,day,open,severe)
 SELECT id,class,date(occurred),(doc->>'$.status')='open',(doc->>'$.kind') IN('major_infraction','emergency')
 FROM incidents WHERE id=? ON CONFLICT(id) DO UPDATE SET class=excluded.class,day=excluded.day,open=excluded.open,severe=excluded.severe",&[&row.id])
    }
    fn delete_incident(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM dashboard_incidents WHERE id=?", &[id])?;
        self.0.execute(
            "DELETE FROM teacher_workflow_states WHERE workflow='discipline' AND target=?",
            &[id],
        )?;
        self.0.execute("DELETE FROM incidents WHERE id=?", &[id])
    }
    fn participants_of(&self, ids: &[String]) -> Result<Vec<Involvement>> {
        self.query("SELECT doc FROM incident_participants WHERE incident IN (SELECT value FROM json_each(?)) ORDER BY id",&[&encode(&ids)?])
    }
    fn involvement(&self, id: &str) -> Result<Option<Involvement>> {
        Ok(self
            .query("SELECT doc FROM incident_participants WHERE id=?", &[id])?
            .pop())
    }
    fn store_involvement(&self, row: &Involvement) -> Result<()> {
        self.0.execute("INSERT INTO incident_participants(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn notify_involvement(&self, p: &Profile, row: &Involvement, now: Instant) -> Result<()> {
        let receipt = Receipt::new(p, "addStudentInvolvement", &row.id, row)?;
        receipt.write(self, p, row, &row.id, now)?;
        receipt.event(self, "incident.recorded", &row.id)
    }
    fn delete_involvement(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM incident_participants WHERE id=?", &[id])
    }
    fn action_catalog(&self) -> Result<Vec<DisciplinaryAction>> {
        self.query("SELECT doc FROM disciplinary_actions ORDER BY id", &[])
    }
    fn store_action(&self, row: &DisciplinaryAction) -> Result<()> {
        self.0.execute("INSERT INTO disciplinary_actions(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn remove_action(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM disciplinary_actions WHERE id=?", &[id])
    }
    fn action_in_use(&self, id: &str) -> Result<bool> {
        Ok(!self
            .0
            .documents(
                "SELECT id AS doc FROM applied_discipline WHERE action=? LIMIT 1",
                &[id],
            )?
            .is_empty())
    }
    fn sanctions(&self, ids: &[String]) -> Result<Vec<Applied>> {
        self.query("SELECT doc FROM applied_discipline WHERE incident IN (SELECT value FROM json_each(?)) ORDER BY id",&[&encode(&ids)?])
    }
    fn applied_action(&self, id: &str) -> Result<Option<Applied>> {
        Ok(self
            .query("SELECT doc FROM applied_discipline WHERE id=?", &[id])?
            .pop())
    }
    fn store_applied(&self, row: &Applied) -> Result<()> {
        self.0.execute("INSERT INTO applied_discipline(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])?;
        self.0
            .execute("DELETE FROM dashboard_discipline WHERE id=?", &[&row.id])?;
        if row.status == ActionStatus::Active {
            self.0.execute("INSERT INTO dashboard_discipline(id,incident,starts,ends) SELECT id,incident,doc->>'$.startsAt',doc->>'$.endsAt' FROM applied_discipline WHERE id=?",&[&row.id])?
        }
        Ok(())
    }
    fn incident_state(&self, id: &str) -> Result<Option<State>> {
        Ok(self
            .query(
                "SELECT doc FROM teacher_workflow_states WHERE workflow='discipline' AND target=?",
                &[id],
            )?
            .pop())
    }
    fn save_incident_state(&self, row: &State) -> Result<()> {
        self.0.execute("INSERT INTO teacher_workflow_states(doc) VALUES(?) ON CONFLICT(workflow,target) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn incident_replay(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<State>> {
        key(p, cmd)?.read(self)
    }
    fn incident_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        state: &State,
        now: Instant,
    ) -> Result<()> {
        key(p, cmd)?.write(self, p, state, &state.target_id, now)
    }
    fn authored(
        &self,
        teacher: &ActorId,
        class: &ClassId,
        before: Option<(Instant, String)>,
    ) -> Result<Vec<(Incident, bool)>> {
        let args = [teacher.as_str(), class.as_str()];
        match before {
            None => self.query(
                concat!(
                    include_str!("sql/authored.sql"),
                    " ORDER BY i.occurred DESC,i.id DESC LIMIT 31"
                ),
                &args,
            ),
            Some((date, id)) => self.query(
                concat!(
                    include_str!("sql/authored.sql"),
                    " AND (i.occurred,i.id)<(?3,?4) ORDER BY i.occurred DESC,i.id DESC LIMIT 31"
                ),
                &[
                    args[0],
                    args[1],
                    &date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    &id,
                ],
            ),
        }
    }
}
