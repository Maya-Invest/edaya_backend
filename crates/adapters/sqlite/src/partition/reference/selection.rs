//! Select the same dependency-ordered table set when building and validating a snapshot.
use super::*;
use serde_json::json;

macro_rules! printed_images {
    () => {
        "('school.logo','school.crest','school.stamp','school.signature','teacher.signature','student.portrait')"
    };
}

pub(super) fn conversation_tables() -> impl Iterator<Item = &'static Table> {
    TABLES.iter().filter(|t| t.authority == Owner::Conversation)
}

pub(super) fn tables(
    dest: &Key,
    full: bool,
    base: &Value,
    versions: &Value,
) -> impl Iterator<Item = &'static Table> {
    TABLES.iter().filter(move |t| {
        t.relevant(dest, full) && (full || base.is_null() || base[t.name] != versions[t.name])
    })
}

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
            // Bulletins print these images. Leave out finished PDFs, which only
            // School reads and which grow with every issued document.
            "attachments" => concat!("doc->>'$.purpose' IN ", printed_images!()),
            "detached_files" => concat!(
                "id IN (SELECT id FROM attachments WHERE doc->>'$.purpose' IN ",
                printed_images!(),
                ")"
            ),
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
    fn relevant(&self, dest: &Key, full: bool) -> bool {
        if !dest.owner().contains(self.name) {
            return false;
        }
        dest.owner() == Owner::SchoolAnalytics
            || self.authority == Owner::School
            || (full && self.authority == dest.owner())
            || (dest.owner() == Owner::SchoolNotifications && self.authority == Owner::Conversation)
            || (full && self.authority == Owner::SchoolAnalytics)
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
            if filter.contains("?1") {
                args.push(year.as_str())
            }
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
}
impl<D: Sql> Partition<'_, D> {
    pub fn school_snapshot(&self, dest: &Key, initial: bool) -> Result<Value> {
        self.snapshot_since(dest, initial, &Value::Null)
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
            for t in conversation_tables() {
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
        for t in tables(dest, full, since, &versions) {
            data.insert(t.name.into(), t.rows(self.db, dest, full)?);
        }
        Ok(
            json!({"target":dest,"initial":initial,"rebuild":rebuild,"base":since,"versions":versions,"tables":data}),
        )
    }
}
