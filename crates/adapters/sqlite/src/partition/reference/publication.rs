//! Capture local writes in order and project received row events through the
//! existing outbox and receipt protocol, on the caller's transaction.
use super::*;

pub const ROWS: &str = "_rows";
impl Table {
    fn project(&self, db: &impl Sql, old: &Value, new: &Value) -> Result<()> {
        let names = self.cols.join(",");
        let fields = (0..self.cols.len())
            .map(|i| format!("json_extract(?1,'$[{i}]')"))
            .collect::<Vec<_>>()
            .join(",");
        if new.is_null() || !old.is_null() {
            let filters = self
                .keys
                .iter()
                .enumerate()
                .map(|(i, c)| format!("{c} IS json_extract(?2,'$[{i}]')"))
                .collect::<Vec<_>>()
                .join(" AND ");
            if self.keys.is_empty() {
                return Err(Error::Storage);
            }
            let sql = if new.is_null() {
                format!(
                    "DELETE FROM {} WHERE ?1 IS NOT NULL AND {filters}",
                    self.name
                )
            } else {
                format!(
                    "UPDATE {} SET ({names})=({fields}) WHERE {filters}",
                    self.name
                )
            };
            db.execute(&sql, &[&new.to_string(), &old.to_string()])?;
        } else {
            let conflict = if self.keys.is_empty() {
                String::new()
            } else {
                let update = self
                    .cols
                    .iter()
                    .map(|c| format!("{c}=excluded.{c}"))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(
                    " ON CONFLICT({}) DO UPDATE SET {update}",
                    self.keys.join(",")
                )
            };
            db.execute(
                &format!(
                    "INSERT INTO {}({names}) VALUES({fields}){conflict}",
                    self.name
                ),
                &[&new.to_string()],
            )?;
        }
        Ok(())
    }
}
impl<D: Sql> Partition<'_, D> {
    pub fn pending_changes(&self) -> Result<bool> {
        Ok(!self
            .db
            .documents(
                "SELECT '1' AS doc FROM object_outbox WHERE stream=? AND delivered IS NULL LIMIT 1",
                &[ROWS],
            )?
            .is_empty())
    }
    /// A no-op replay still depends on any earlier unacknowledged changes.
    pub fn publish_or_pending(&self, at: i64) -> Result<Option<String>> {
        match self.publish_changes(at)? {
            Some(id) => Ok(Some(id)),
            None => self.latest_pending_change(),
        }
    }
    pub fn latest_pending_change(&self) -> Result<Option<String>> {
        let dest = Key::School(self.key.school().ok_or(Error::Forbidden)?.to_owned());
        Ok(self
            .db
            .documents(
                "SELECT event AS doc FROM object_outbox WHERE destination=? AND stream=? AND delivered IS NULL ORDER BY generation DESC,serial DESC LIMIT 1",
                &[&dest.name(), ROWS],
            )?
            .pop())
    }
    pub fn start_changes(&self) -> Result<()> {
        self.db
            .execute("INSERT INTO object_recording VALUES(1)", &[])
    }
    pub fn publish_changes(&self, at: i64) -> Result<Option<String>> {
        let dest = Key::School(self.key.school().ok_or(Error::Forbidden)?.to_owned());
        self.db.execute("DELETE FROM object_recording", &[])?;
        let rows = self.db.documents(
            "SELECT entry AS doc FROM object_changes ORDER BY serial",
            &[],
        )?;
        if rows.is_empty() {
            return Ok(None);
        }
        let payload: Value =
            serde_json::from_str(&format!("[{}]", rows.join(","))).map_err(|_| Error::Storage)?;
        let id = crate::generate_id();
        self.enqueue(&dest, ROWS, &id, &id, &payload, at)?;
        self.db.execute("DELETE FROM object_changes", &[])?;
        Ok(Some(id))
    }
    /// Return notification keys only for inserted notes in this exact thread.
    pub fn projected_notes(&self, event: &Event) -> Result<Vec<String>> {
        let Key::Conversation(school, id) = &event.source else {
            return Err(Error::Forbidden);
        };
        if self.key != &Key::School(school.clone()) || event.stream != ROWS {
            return Err(Error::Forbidden);
        }
        let mut notes = Vec::new();
        for row in event.payload.as_array().ok_or(Error::Forbidden)? {
            if row[0] == "conversation_notes" && row[1].is_null() {
                let note: edaya_school::domain::communications::conversation::Note =
                    serde_json::from_str(row[2][0].as_str().ok_or(Error::Storage)?)
                        .map_err(|_| Error::Storage)?;
                if note.conversation_id != *id || note.school_id.as_str() != school {
                    return Err(Error::Forbidden);
                }
                notes.push(format!("{id}:{}", note.sequence));
            }
        }
        Ok(notes)
    }

    pub fn project_changes(&self, event: &Event) -> Result<Outcome> {
        if event.stream != ROWS
            || !matches!(self.key, Key::School(_))
            || !matches!(
                event.source,
                Key::SchoolYear(..)
                    | Key::SchoolFinance(_)
                    | Key::SchoolNotifications(_)
                    | Key::Conversation(..)
            )
        {
            return Err(Error::Forbidden);
        }
        self.receive_with(event, |db, e| {
            db.execute("INSERT INTO object_applying VALUES(?)", &[&e.source.name()])?;
            for row in e.payload.as_array().ok_or(Error::Forbidden)? {
                let table = TABLES
                    .iter()
                    .find(|t| row[0] == t.name)
                    .ok_or(Error::Forbidden)?;
                // These annual commands recompute denormalized curriculum
                // fields on the same transaction as progress and report changes.
                let curriculum = matches!(e.source, Key::SchoolYear(..))
                    && matches!(table.name, "class_subjects" | "grade_levels" | "subjects");
                let school_effect = matches!(e.source, Key::SchoolYear(..))
                    && matches!(
                        table.name,
                        "incidents"
                            | "incident_participants"
                            | "disciplinary_actions"
                            | "applied_discipline"
                            | "documents"
                            | "document_numbers"
                            | "family_papers"
                    );
                let contact = matches!(e.source, Key::SchoolNotifications(_))
                    && matches!(table.name, "staff_members" | "guardians" | "teachers");
                if table.authority != e.source.owner()
                    && !curriculum
                    && !contact
                    && !school_effect
                    && !matches!(
                        table.authority,
                        Owner::SchoolAnalytics | Owner::SchoolNotifications
                    )
                {
                    return Err(Error::Forbidden);
                }
                table.project(db, &row[1], &row[2])?;
            }
            db.execute("DELETE FROM object_applying", &[])
        })
    }
}
