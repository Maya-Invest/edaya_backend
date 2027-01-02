use crate::school::read_models::{directory, profiles};
use crate::{Sql, Store, common::digest};
use edaya_school::domain::{people::family::Guardian, *};

use edaya_school::ports::people::{Creation, IdGenerator, Registry};

fn keys(p: &Profile, cmd: Creation<'_>) -> Result<(String, String)> {
    let key = digest(&(
        &p.school_id,
        p.kind,
        &p.actor_id,
        &p.subject_id,
        format!("createHuman:{}", cmd.group()),
        cmd.request_id(),
    ))?;
    let hash = match cmd {
        Creation::Staff(c) => digest(c)?,
        Creation::Teacher(c) => digest(c)?,
        Creation::Student(c) => digest(c)?,
        Creation::Guardian(c) => digest(c)?,
    };
    Ok((key, hash))
}

impl<D: Sql> IdGenerator for Store<D> {
    fn generate_id(&self) -> String {
        crate::generate_id()
    }
}

impl<D: Sql> Registry for Store<D> {
    fn replay_creation(&self, p: &Profile, cmd: Creation<'_>) -> Result<Option<String>> {
        let (key, hash) = keys(p, cmd)?;
        let row: Option<(String,String)>=self.query("SELECT json_array(digest,result->>'$.id') AS doc FROM command_receipts WHERE scope=?",&[&key])?.pop();
        match row {
            Some((stored, _)) if stored != hash => Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            )),
            Some((_, id)) => Ok(Some(id)),
            None => Ok(None),
        }
    }
    fn finish_creation(
        &self,
        p: &Profile,
        cmd: Creation<'_>,
        id: &str,
        now: Instant,
    ) -> Result<()> {
        let (key, hash) = keys(p, cmd)?;
        self.0.execute(
            "INSERT INTO command_receipts(scope,digest,result) VALUES (?,?,json_object('id',?))",
            &[&key, &hash, id],
        )?;
        self.0.execute("INSERT INTO command_audit(scope,action,actor,resource,recorded_at) VALUES(?,'human-created',?,?,?)",
            &[&key,p.actor_id.as_str(),id,&now.to_rfc3339_opts(chrono::SecondsFormat::Millis,true)])
    }
    fn registered_student(&self, id: &StudentId) -> Result<Option<Student>> {
        Ok(self
            .query("SELECT doc FROM students WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn registered_guardian(&self, id: &ActorId) -> Result<Option<Guardian>> {
        Ok(self
            .query("SELECT doc FROM guardians WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn identifier_taken(&self, cmd: Creation<'_>, identifier: &str) -> Result<bool> {
        let sql = match cmd {
            Creation::Staff(_) => {
                "SELECT id AS doc FROM staff_members WHERE doc->>'$.identifier'=?"
            }
            Creation::Teacher(_) => "SELECT id AS doc FROM teachers WHERE doc->>'$.identifier'=?",
            Creation::Student(_) => "SELECT id AS doc FROM students WHERE doc->>'$.identifier'=?",
            Creation::Guardian(_) => "SELECT id AS doc FROM guardians WHERE doc->>'$.identifier'=?",
        };
        Ok(!self.0.documents(sql, &[identifier])?.is_empty())
    }
    fn insert_student(&self, s: &Student) -> Result<()> {
        directory::write_student(&self.0, s, false)
    }
    fn update_student(&self, s: &Student) -> Result<()> {
        directory::write_student(&self.0, s, true)
    }
    fn insert_guardian(&self, g: &Guardian) -> Result<()> {
        profiles::save_guardian(&self.0, g, false)
    }
    fn guardian_has_dependencies(&self, id: &ActorId) -> Result<bool> {
        Ok(!self
            .0
            .documents(
                "SELECT id AS doc FROM guardian_links WHERE guardian=? LIMIT 1",
                &[id.as_str()],
            )?
            .is_empty())
    }
    fn delete_guardian(&self, id: &ActorId) -> Result<()> {
        self.0.execute(
            "DELETE FROM profiles WHERE kind='guardian' AND actor=?",
            &[id.as_str()],
        )?;
        self.0
            .execute("DELETE FROM guardians WHERE id=?", &[id.as_str()])
    }
}
