//! The compiler extracts writable columns from the reviewed SQLite DDL. Row
//! envelopes never contain SQL. Project parents before children, and prune in
//! the opposite order, leaving each aggregate's authoritative rows untouched.
use super::*;
use serde_json::json;
struct Table {
    name: &'static str,
    authority: Owner,
    cols: &'static [&'static str],
    all: &'static [&'static str],
    keys: &'static [&'static str],
}
include!(concat!(env!("OUT_DIR"), "/tables.rs"));
pub const WATCH: &str = include_str!(concat!(env!("OUT_DIR"), "/watch.sql"));

impl Table {
    fn select(&self, dest: &Key) -> Option<&'static str> {
        if !matches!(dest, Key::SchoolYear(..)) {
            return None;
        }
        let pred = match self.name {
            "incidents" => {
                "(class IS NULL OR class IN (SELECT id FROM classes WHERE year=?1)) AND (lesson IS NULL OR lesson IN (SELECT id FROM lessons WHERE class IN (SELECT id FROM classes WHERE year=?1)))"
            }
            "incident_participants" | "applied_discipline" => {
                "incident IN (SELECT id FROM incidents WHERE (class IS NULL OR class IN (SELECT id FROM classes WHERE year=?1)) AND (lesson IS NULL OR lesson IN (SELECT id FROM lessons WHERE class IN (SELECT id FROM classes WHERE year=?1))))"
            }
            "dashboard_discipline" => {
                "incident IN (SELECT id FROM dashboard_incidents WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "feedback_comment_audit" => {
                "target IN (SELECT id FROM feedback_targets WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "subject_enrollments" => {
                "offering IN (SELECT id FROM class_subjects WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "attendance_marks" => {
                "sheet IN (SELECT id FROM attendance_sheets WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "mark_history" => {
                "mark IN (SELECT id FROM attendance_marks WHERE sheet IN (SELECT id FROM attendance_sheets WHERE class IN (SELECT id FROM classes WHERE year=?1)))"
            }
            "marks_corrections" | "assessment_results" | "grade_scores" => {
                "assessment IN (SELECT id FROM assessment_events WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "report_replacements" => {
                "report IN (SELECT id FROM report_cards WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "dashboard_reports" => "period IN (SELECT id FROM academic_periods WHERE year=?1)",
            "class_subject_progress" => {
                "lesson IN (SELECT id FROM lessons WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "feedback_rounds" | "report_modules" => "doc->>'$.academicYearId'=?1",
            "class_subject_matters" => {
                // Unary + removes the SELECT column's TEXT affinity. The JSON
                // expression has none, so SQLite can seek offering_chapter.
                "doc->>'$.classSubjectId' IN (SELECT +id FROM class_subjects WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "resource_allocations" => {
                "class IN (SELECT id FROM classes WHERE year=?1) OR lesson IN (SELECT id FROM lessons WHERE class IN (SELECT id FROM classes WHERE year=?1)) OR assessment IN (SELECT id FROM assessment_events WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            "feedback_slots" | "feedback_outbox" => {
                "campaign IN (SELECT id FROM feedback_rounds WHERE doc->>'$.academicYearId'=?1)"
            }
            "feedback_responses" | "feedback_snapshots" => {
                "target IN (SELECT id FROM feedback_targets WHERE class IN (SELECT id FROM classes WHERE year=?1))"
            }
            _ if self.all.contains(&"year") => "year=?1",
            _ if self.all.contains(&"class") => "class IN (SELECT id FROM classes WHERE year=?1)",
            _ => return None,
        };
        Some(pred)
    }
    fn relevant(&self, dest: &Key, initial: bool) -> bool {
        if !dest.owner().contains(self.name) {
            return false;
        }
        dest.owner() == Owner::SchoolAnalytics
            || self.authority == Owner::School
            || (initial && self.authority == dest.owner())
            || (dest.owner() == Owner::SchoolNotifications && self.authority == Owner::Conversation)
            || (initial && self.authority == Owner::SchoolAnalytics)
            || (dest.owner() == Owner::SchoolNotifications
                && matches!(
                    self.name,
                    "message_deliveries" | "notification_outbox" | "account_languages"
                ))
            || (dest.owner() == Owner::SchoolYear && self.name == "teacher_workflow_states")
            || self.name == "fee_runs"
            || self.name == "subject_matters"
            || (self.authority != dest.owner()
                && matches!(
                    self.name,
                    "teacher_assignments"
                        | "assessment_events"
                        | "lessons"
                        | "notification_settings"
                        | "account_languages"
                ))
    }
    fn rows<D: Sql>(&self, db: &D, dest: &Key, full: bool) -> Result<Value> {
        let mut sql = format!(
            "SELECT json_array(rowid,{}) AS doc FROM {}",
            self.cols.join(","),
            self.name
        );
        let mut args = Vec::new();
        if let Key::Conversation(_, thread) = dest
            && matches!(
                self.name,
                "conversations" | "conversation_notes" | "conversation_reads"
            )
        {
            sql.push_str(if self.name == "conversations" {
                " WHERE id=?"
            } else {
                " WHERE thread=?"
            });
            args.push(thread.as_str());
        }
        if let Key::SchoolYear(_, year) = dest
            && self.name == "teacher_workflow_states"
        {
            // Only discipline is written by School. Other workflows belong
            // to the year and are hydrated only on initial load or rebuild.
            sql.push_str(" WHERE ");
            if full {
                // Two index ranges keep the non-discipline portion seekable.
                sql.push_str("rowid IN (
                    SELECT rowid FROM teacher_workflow_states WHERE workflow < 'discipline'
                    UNION ALL SELECT rowid FROM teacher_workflow_states WHERE workflow > 'discipline'
                    UNION ALL SELECT rowid FROM teacher_workflow_states WHERE ");
            }
            sql.push_str("(workflow='discipline' AND target IN (SELECT i.id FROM incidents i JOIN classes c ON c.id=i.class WHERE c.year=?1))");
            if full {
                sql.push(')');
            }
            args.push(year.as_str());
        }
        if let (Key::SchoolYear(_, year), Some(filter)) = (dest, self.select(dest)) {
            sql.push_str(" WHERE ");
            sql.push_str(filter);
            args.push(year.as_str())
        }
        if matches!(
            self.name,
            "permission_defaults"
                | "permission_manuals"
                | "permission_bindings"
                | "permission_assignments"
                | "staff_assignments"
        ) {
            // A historical import may have removed a staff member without
            // cascading an old grant. Never hydrate a grant with no principal.
            sql.push_str(if args.is_empty() { " WHERE " } else { " AND " });
            sql.push_str(
                "staff IN (SELECT id FROM staff_members) AND year IN (SELECT id FROM years)",
            );
        }
        sql.push_str(" ORDER BY rowid");
        let mut rows = Vec::new();
        for row in db.documents(&sql, &args)? {
            rows.push(serde_json::from_str::<Value>(&row).map_err(|_| Error::Storage)?);
        }
        Ok(Value::Array(rows))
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
impl<D: Sql> Partition<'_, D> {
    pub fn school_snapshot(&self, dest: &Key, initial: bool) -> Result<Value> {
        self.snapshot_since(dest, initial, &Value::Null)
    }
    pub fn versions(&self) -> Result<Value> {
        self.one(
            "SELECT json_group_object(resource,revision) AS doc FROM object_versions",
            &[],
        )?
        .ok_or(Error::Storage)
    }
    /// Approved import groups can affect more than one owner. Advance one
    /// generation with the group transaction, never with an individual row.
    pub fn imported(&self) -> Result<()> {
        if !matches!(self.key, Key::School(_)) {
            return Err(Error::Forbidden);
        }
        self.db.execute("INSERT INTO object_versions VALUES('_import',1) ON CONFLICT(resource) DO UPDATE SET revision=revision+1",&[])?;
        self.db.execute("UPDATE object_subscriptions SET dirty=1 WHERE scope='school' AND (substr(target,4) LIKE '{\"schoolYear\":%' OR substr(target,4) LIKE '{\"schoolFinance\":%' OR substr(target,4) LIKE '{\"schoolAnalytics\":%')",&[])
    }
    /// The school calendar spans years, while an occurrence and its sheet
    /// must always be installed together in the affected year.
    pub fn scheduled(&self, year: &str) -> Result<()> {
        let Key::School(id) = self.key else {
            return Err(Error::Forbidden);
        };
        let target = Key::SchoolYear(id.clone(), year.into());
        self.key.check_peer(&target)?;
        self.db.execute("INSERT INTO object_versions VALUES(?,1) ON CONFLICT(resource) DO UPDATE SET revision=revision+1", &[&format!("schedule/{year}")])?;
        self.db.execute(
            "UPDATE object_subscriptions SET dirty=1 WHERE target=? AND scope='school'",
            &[&target.name()],
        )
    }
    /// A running import can invalidate analytics faster than a snapshot crosses
    /// the network. Decide whether to read at the school and register any
    /// new subscription in the same source transaction.
    pub fn subscribe_school(
        &self,
        dest: &Key,
        initial: bool,
        since: &Value,
        at: i64,
    ) -> Result<Option<Lease>> {
        let Key::School(id) = self.key else {
            return Err(Error::Forbidden);
        };
        self.key.check_peer(dest)?;
        if dest.school() != Some(id.as_str()) {
            return Err(Error::Forbidden);
        }
        if matches!(dest, Key::SchoolAnalytics(_))
            && !self
                .db
                .documents(
                    "SELECT '1' AS doc FROM import_batches WHERE doc->>'$.state'='running' LIMIT 1",
                    &[],
                )?
                .is_empty()
        {
            return Ok(None);
        }
        let payload = self.snapshot_since(dest, initial, since)?;
        let ticket = self.subscribe(dest, "school", id, at)?;
        Ok(Some(Lease { ticket, payload }))
    }

    pub fn snapshot_since(&self, dest: &Key, initial: bool, since: &Value) -> Result<Value> {
        self.key.check_peer(dest)?;
        if let Key::Conversation(school, _) = dest {
            if !initial
                || !matches!(self.key, Key::School(s) | Key::SchoolNotifications(s) if s == school)
            {
                return Err(Error::Forbidden);
            }
            // Recover a pre-existing thread by id, without any school-wide versions or data.
            let mut tables = serde_json::Map::new();
            for t in TABLES.iter().filter(|t| t.authority == Owner::Conversation) {
                tables.insert(t.name.into(), t.rows(self.db, dest, true)?);
            }
            return Ok(json!({"target":dest,"tables":tables}));
        }
        if !matches!(self.key, Key::School(_)) || dest.school() != self.key.school() {
            return Err(Error::Forbidden);
        }
        if let Key::SchoolYear(_, year) = dest
            && self
                .db
                .documents("SELECT '1' AS doc FROM years WHERE id=?", &[year])?
                .is_empty()
        {
            return Err(Error::Forbidden);
        }
        let versions = self.versions()?;
        let rebuild = !initial
            && match dest {
                Key::SchoolYear(_, year) => {
                    let schedule = format!("schedule/{year}");
                    versions["_import"] != since["_import"]
                        || versions[&schedule] != since[&schedule]
                }
                Key::SchoolFinance(_) => versions["_import"] != since["_import"],
                _ => false,
            };
        let mut data = serde_json::Map::new();
        let full = initial || rebuild;
        for t in TABLES.iter().filter(|t| t.relevant(dest, full)) {
            if full || since.is_null() || since[t.name] != versions[t.name] {
                data.insert(t.name.into(), t.rows(self.db, dest, full)?);
            }
        }
        Ok(
            json!({"target":dest,"initial":initial,"rebuild":rebuild,"base":since,"versions":versions,"tables":data}),
        )
    }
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
            for t in TABLES.iter().filter(|t| t.authority == Owner::Conversation) {
                t.upsert(self.db, tables[t.name].as_array().ok_or(Error::Storage)?)?;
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
            return Ok(());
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
        let selected: Vec<_> = TABLES
            .iter()
            .filter(|t| {
                t.relevant(self.key, full)
                    && (full || base.is_null() || base[t.name] != snapshot["versions"][t.name])
            })
            .collect();
        if tables.len() != selected.len() {
            return Err(Error::Storage);
        }
        // Analytics is a read-only mirror. It must apply edits and removals
        // even for jobs whose executing owner preserves local progress.
        let analytics = self.key.owner() == Owner::SchoolAnalytics;
        let preserve_progress = !full && !analytics;
        if !initial {
            for t in selected.iter().rev() {
                if rebuild {
                    self.db.execute(&format!("DELETE FROM {}", t.name), &[])?;
                    continue;
                }
                if matches!(self.key, Key::SchoolYear(..)) && t.name == "teacher_workflow_states" {
                    // Rowids are local to each database. Keep annual logbooks
                    // intact even when their rowids collide with School rows.
                    self.db.execute(
                        "DELETE FROM teacher_workflow_states WHERE workflow='discipline'",
                        &[],
                    )?;
                    continue;
                }
                if preserve_progress
                    && matches!(
                        t.name,
                        "fee_runs" | "message_deliveries" | "notification_outbox"
                    )
                {
                    continue;
                }
                let rows = tables
                    .get(t.name)
                    .and_then(Value::as_array)
                    .ok_or(Error::Storage)?;
                let ids: Vec<_> = rows
                    .iter()
                    .map(|r| r[0].as_i64().ok_or(Error::Storage))
                    .collect::<Result<_>>()?;
                self.db.execute(
                    &format!(
                        "DELETE FROM {} WHERE rowid NOT IN (SELECT value FROM json_each(?))",
                        t.name
                    ),
                    &[&json!(ids).to_string()],
                )?;
            }
        }
        for t in selected {
            let rows = tables
                .get(t.name)
                .and_then(Value::as_array)
                .ok_or(Error::Storage)?;
            if !full
                && matches!(self.key, Key::SchoolYear(..))
                && t.name == "teacher_workflow_states"
            {
                for chunk in rows.chunks(128) {
                    self.db.execute("INSERT INTO teacher_workflow_states(doc) SELECT value->>'$[1]' FROM json_each(?)", &[&json!(chunk).to_string()])?;
                }
            } else if preserve_progress
                && matches!(t.name, "message_deliveries" | "notification_outbox")
            {
                // Other producers only append new jobs. An old source snapshot
                // cannot reset a reserved, sent or uncertain provider attempt.
                for chunk in rows.chunks(128) {
                    let insert = if t.name == "message_deliveries" {
                        "INSERT INTO message_deliveries(doc,trail) SELECT value->>'$[1]',value->>'$[2]' FROM json_each(?) WHERE true ON CONFLICT(id) DO NOTHING"
                    } else {
                        "INSERT INTO notification_outbox(delivery,status,attempts,next_attempt,last_failure,scope) SELECT value->>'$[1]',value->>'$[2]',value->>'$[3]',value->>'$[4]',value->>'$[5]',value->>'$[6]' FROM json_each(?) WHERE true ON CONFLICT(delivery) DO NOTHING"
                    };
                    self.db.execute(insert, &[&json!(chunk).to_string()])?;
                }
            } else if preserve_progress && t.name == "fee_runs" {
                // Placement can enqueue runs. Never replace a cursor or a paid
                // ledger entry from an older eligibility snapshot.
                for chunk in rows.chunks(128) {
                    self.db.execute("INSERT INTO fee_runs(doc) SELECT value->>'$[1]' FROM json_each(?) WHERE true ON CONFLICT(id) DO NOTHING",&[&json!(chunk).to_string()])?;
                }
            } else {
                t.upsert(self.db, rows)?;
            }
            if analytics {
                let count: usize = self
                    .one(
                        &format!("SELECT CAST(count(*) AS TEXT) AS doc FROM {}", t.name),
                        &[],
                    )?
                    .ok_or(Error::Storage)?;
                if count != rows.len() {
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
}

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
