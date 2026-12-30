//! Check the destination and base before modifying data. The host transaction
//! covers the lease, row replacements, version update and final school check.
use super::*;
use serde_json::json;

impl<D: Sql> Partition<'_, D> {
    pub fn initialized(&self) -> Result<bool> {
        Ok(!self
            .db
            .documents("SELECT '1' AS doc FROM school WHERE slot=1", &[])?
            .is_empty())
    }
    pub fn install_school(&self, snapshot: &Value) -> Result<()> {
        if self.key.school().is_none()
            || matches!(self.key, Key::School(_))
            || snapshot["target"] != json!(self.key)
        {
            return Err(Error::Forbidden);
        }
        if let Key::Conversation(school, id) = self.key {
            return self.install_conversation(snapshot, school, id);
        }
        let initial = !self.initialized()?;
        if snapshot["initial"] != initial {
            return Err(Error::Forbidden);
        }
        let versions = snapshot["versions"].as_object().ok_or(Error::Storage)?;
        let base = &snapshot["base"];
        if !base.is_null() && self.versions()? != *base {
            return Err(Error::Forbidden);
        }
        let rebuild = snapshot["rebuild"] == true;
        let full = initial || rebuild;
        if !initial && self.pending_changes()? {
            return Err(Error::Storage);
        }
        let tables = snapshot["tables"].as_object().ok_or(Error::Storage)?;

        let selected = selection::tables(self.key, full, base, &snapshot["versions"])
            .map(|table| {
                let rows = tables
                    .get(table.name)
                    .and_then(Value::as_array)
                    .ok_or(Error::Storage)?;
                Ok(Replacement {
                    table,
                    rows,
                    mode: table.mode(self.key.owner(), full),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if tables.len() != selected.len() {
            return Err(Error::Storage);
        }

        // Remove children first, then restore parents before their dependents.
        if !initial {
            for replacement in selected.iter().rev() {
                replacement.prune(self.db)?;
            }
        }
        for replacement in selected {
            replacement.install(self.db)?;
            if self.key.owner() == Owner::SchoolAnalytics {
                let count: usize = self
                    .one(
                        &format!(
                            "SELECT CAST(count(*) AS TEXT) AS doc FROM {}",
                            replacement.table.name
                        ),
                        &[],
                    )?
                    .ok_or(Error::Storage)?;
                if count != replacement.rows.len() {
                    return Err(Error::Storage);
                }
            }
        }
        self.db.execute("DELETE FROM object_versions", &[])?;
        self.db.execute(
            "INSERT INTO object_versions(resource,revision) SELECT key,value FROM json_each(?)",
            &[&json!(versions).to_string()],
        )?;
        if self
            .db
            .documents("SELECT school_id AS doc FROM school WHERE slot=1", &[])?
            .first()
            .map(String::as_str)
            != self.key.school()
        {
            return Err(Error::Forbidden);
        }
        Ok(())
    }

    fn install_conversation(&self, snapshot: &Value, school: &str, id: &str) -> Result<()> {
        if !self
            .db
            .documents("SELECT id AS doc FROM conversations LIMIT 1", &[])?
            .is_empty()
        {
            return Err(Error::Forbidden);
        }
        let tables = snapshot["tables"].as_object().ok_or(Error::Storage)?;
        if tables.len() != 3 {
            return Err(Error::Forbidden);
        }
        for t in selection::conversation_tables() {
            t.upsert(
                self.db,
                tables
                    .get(t.name)
                    .and_then(Value::as_array)
                    .ok_or(Error::Storage)?,
            )?;
        }
        if !self
            .db
            .documents(
                "SELECT id AS doc FROM conversations WHERE id<>? OR school<>? LIMIT 1",
                &[id, school],
            )?
            .is_empty()
        {
            return Err(Error::Forbidden);
        }

        Ok(())
    }
}

// Choose pruning and insertion together so both halves protect the same rows.
enum Mode {
    Full,
    Mirror,
    Discipline,
    Append(&'static str),
}

impl Table {
    fn mode(&self, owner: Owner, full: bool) -> Mode {
        if full {
            return Mode::Full;
        }
        // Analytics must mirror updates and removals even for jobs whose
        // execution owner retains a cursor or an in-flight delivery attempt.
        if owner == Owner::SchoolAnalytics {
            return Mode::Mirror;
        }
        match self.name {
            "teacher_workflow_states" if owner == Owner::SchoolYear => Mode::Discipline,
            "fee_runs" => Mode::Append(
                "INSERT INTO fee_runs(doc) SELECT value->>'$[1]' FROM json_each(?) WHERE true ON CONFLICT(id) DO NOTHING",
            ),
            "message_deliveries" => Mode::Append(
                "INSERT INTO message_deliveries(doc,trail) SELECT value->>'$[1]',value->>'$[2]' FROM json_each(?) WHERE true ON CONFLICT(id) DO NOTHING",
            ),
            "notification_outbox" => Mode::Append(
                "INSERT INTO notification_outbox(delivery,status,attempts,next_attempt,last_failure,scope) SELECT value->>'$[1]',value->>'$[2]',value->>'$[3]',value->>'$[4]',value->>'$[5]',value->>'$[6]' FROM json_each(?) WHERE true ON CONFLICT(delivery) DO NOTHING",
            ),
            _ => Mode::Mirror,
        }
    }
    fn upsert<D: Sql>(&self, db: &D, rows: &[Value]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let names = self.cols.join(",");
        let fields = (0..=self.cols.len())
            .map(|i| format!("json_extract(value,'$[{i}]')"))
            .collect::<Vec<_>>()
            .join(",");
        let update = self
            .cols
            .iter()
            .map(|c| format!("{c}=excluded.{c}"))
            .collect::<Vec<_>>()
            .join(",");
        let change = self
            .cols
            .iter()
            .map(|c| format!("{}.{c} IS NOT excluded.{c}", self.name))
            .collect::<Vec<_>>()
            .join(" OR ");
        let sql = format!(
            "INSERT INTO {}(rowid,{names}) SELECT {fields} FROM json_each(?) WHERE true ON CONFLICT(rowid) DO UPDATE SET {update} WHERE {change}",
            self.name
        );
        for batch in rows.chunks(128) {
            db.execute(&sql, &[&json!(batch).to_string()])?;
        }
        Ok(())
    }
}

struct Replacement<'a> {
    table: &'static Table,
    rows: &'a [Value],
    mode: Mode,
}

impl Replacement<'_> {
    fn prune(&self, db: &impl Sql) -> Result<()> {
        match self.mode {
            Mode::Full => db.execute(&format!("DELETE FROM {}", self.table.name), &[]),
            Mode::Discipline => db.execute(
                "DELETE FROM teacher_workflow_states WHERE workflow='discipline'",
                &[],
            ),
            Mode::Append(_) => Ok(()),
            Mode::Mirror => {
                let ids: Vec<_> = self
                    .rows
                    .iter()
                    .map(|r| r[0].as_i64().ok_or(Error::Storage))
                    .collect::<Result<_>>()?;
                db.execute(
                    &format!(
                        "DELETE FROM {} WHERE rowid NOT IN (SELECT value FROM json_each(?))",
                        self.table.name
                    ),
                    &[&json!(ids).to_string()],
                )
            }
        }
    }

    fn install(&self, db: &impl Sql) -> Result<()> {
        let insert = match self.mode {
            Mode::Full | Mode::Mirror => return self.table.upsert(db, self.rows),
            // School rowids may collide with annual logbooks. Allocate local rowids.
            Mode::Discipline => {
                "INSERT INTO teacher_workflow_states(doc) SELECT value->>'$[1]' FROM json_each(?)"
            }
            Mode::Append(sql) => sql,
        };
        for chunk in self.rows.chunks(128) {
            db.execute(insert, &[&json!(chunk).to_string()])?;
        }
        Ok(())
    }
}
