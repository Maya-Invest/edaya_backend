use crate::school::{read_models::records::page_sql, receipts::Receipt};
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ActorId, ClassId, Error, Instant, Profile, Result};

use edaya_school::domain::school_life::incidents::*;
use edaya_school::ports::{
    read_models::Query,
    school_life::{IncidentCommand as Command, IncidentEntity, IncidentRows, Incidents},
};
use serde_json::json;

fn column(entity: IncidentEntity, field: &str) -> Result<String> {
    if !field.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::Storage);
    }
    use IncidentEntity::*;
    Ok(match (entity, field) {
        (_, "id") => "r.id".into(),
        (Incidents, "classGroupId") => "r.class".into(),
        (Incidents, "lessonSessionId") => "r.lesson".into(),
        (Incidents, "reporterId") => "r.reporter".into(),
        (Incidents, "date") => "r.occurred".into(),
        (Involvements | Applied, "studentId") => "r.student".into(),
        (Involvements | Applied, "incidentId") => "r.incident".into(),
        (Applied, "disciplinaryActionId") => "r.action".into(),
        _ => format!("(r.doc->>'$.{field}')"),
    })
}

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
    fn visible_incident(
        &self,
        classes: &[ClassId],
        include_unassigned: bool,
        id: &str,
    ) -> Result<Option<Incident>> {
        let classes = encode(&classes)?;
        let global = if include_unassigned { "1" } else { "0" };
        Ok(self
            .query(
                concat!(include_str!("sql/visible_incidents.sql"), " AND id=?3"),
                &[&classes, global, id],
            )?
            .pop())
    }
    fn incident_page(
        &self,
        classes: &[ClassId],
        include_unassigned: bool,
        entity: IncidentEntity,
        query: Query,
    ) -> Result<IncidentRows> {
        let table = match entity {
            IncidentEntity::Incidents => "incidents r",
            IncidentEntity::Involvements => {
                "incident_participants r JOIN incidents i ON i.id=r.incident"
            }
            IncidentEntity::Applied => "applied_discipline r JOIN incidents i ON i.id=r.incident",
        };
        let parent = if entity == IncidentEntity::Incidents {
            "r"
        } else {
            "i"
        };
        let scope = json!({"classes":classes,"unassigned":include_unassigned}).to_string();
        let source = format!(
            "{table} WHERE ({parent}.class IN (SELECT value FROM json_each(?1,'$.classes')) OR ({parent}.class IS NULL AND ?1->>'$.unassigned'))"
        );
        let count = query.count;
        let (sql, values) = page_sql(
            &self.0,
            &source,
            &scope,
            |f| column(entity, f),
            "r.id",
            query,
        )?;
        let params = [scope.as_str(), values.as_str()];
        if count {
            return self
                .query(&sql, &params)?
                .pop()
                .map(IncidentRows::Count)
                .ok_or(Error::Storage);
        }
        match entity {
            IncidentEntity::Incidents => Ok(IncidentRows::Incidents(self.query(&sql, &params)?)),
            IncidentEntity::Involvements => {
                Ok(IncidentRows::Involvements(self.query(&sql, &params)?))
            }
            IncidentEntity::Applied => Ok(IncidentRows::Applied(self.query(&sql, &params)?)),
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
