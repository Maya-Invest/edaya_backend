//! Assemble the object databases from the same DDL used by the native contract
//! fixtures. Only the repository's CREATE statements are accepted. Keep triggers
//! intact (their bodies include semicolons) and indexes with their tables.
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
};

#[path = "src/platform/schema/mod.rs"]
mod platform;
#[path = "src/school/schema/mod.rs"]
mod school;

const OWNERSHIP: &str = include_str!("../../../docs/durable-objects/storage.csv");
const INFRA: &str = include_str!("src/partition/coordination.sql");

fn statements(schema: &str) -> Vec<String> {
    let mut statements = Vec::<String>::new();
    for line in schema
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("--") && !l.is_empty())
    {
        if line.starts_with("CREATE ") {
            statements.push(String::new());
        }
        let sql = statements.last_mut().expect("Expected CREATE statement");
        sql.push_str(line);
        sql.push('\n');
    }
    statements
}

fn identifier(text: &str) -> &str {
    text.split(['(', ' ', '\n']).next().unwrap()
}

// Use the same Unicode version as str::to_lowercase on both drivers.
// Index by lowercase output so a query only needs its own substitutions.
fn lowercase_table() -> String {
    let mut pairs = Vec::new();
    let mut cased = String::new();
    let mut ignorable = String::new();
    for ch in char::MIN..=char::MAX {
        // Probe Rust's context rule: a cased neighbor makes sigma final,
        // and an ignorable neighbor passes through the preceding A.
        let sample = format!("A{ch}Σ");
        if sample.to_lowercase().ends_with('ς') {
            if sample[1..].to_lowercase().ends_with('ς') {
                cased.push(ch);
            } else {
                ignorable.push(ch);
            }
        }
        if ch.is_ascii() || ch == 'Σ' {
            continue;
        }
        let mut lower = ch.to_lowercase();
        let first = lower.next().unwrap();
        if lower.next().is_some() {
            assert_eq!(ch, 'İ', "new multi-character lowercase mapping");
        } else if first != ch {
            pairs.push((first, ch));
        }
    }
    pairs.sort_unstable();
    format!(
        "const LOWERCASE: &[(char, char)] = &{pairs:?};
        const CASED: &str = {cased:?};
        const IGNORABLE: &str = {ignorable:?};"
    )
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("lowercase.rs"), lowercase_table()).unwrap();
    // The upload manifest is local recovery state in both storage layouts.
    const UPLOADS: &str = "CREATE TABLE IF NOT EXISTS object_uploads(revision TEXT PRIMARY KEY,batch TEXT NOT NULL,due INTEGER NOT NULL,removing INTEGER NOT NULL DEFAULT 0);CREATE INDEX IF NOT EXISTS uploads_due ON object_uploads(due);\n";
    fs::write(
        out.join("native_school.sql"),
        format!("{}{UPLOADS}", school::SCHEMA),
    )
    .unwrap();
    let mut tables = BTreeMap::new();
    let mut inputs = Vec::new();
    for (store, schema) in [
        ("school", school::SCHEMA),
        ("platform", platform::SCHEMA),
        ("identity", include_str!("src/identity/schema/identity.sql")),
    ] {
        for sql in statements(schema) {
            let name = identifier(
                sql.split_once("IF NOT EXISTS ")
                    .expect("Require idempotent DDL")
                    .1,
            );
            assert!(sql.trim_end().ends_with(';'), "{name}");
            let object = if sql.starts_with("CREATE TABLE ") {
                let deps: Vec<_> = sql
                    .split("REFERENCES ")
                    .skip(1)
                    .map(|s| identifier(s).to_owned())
                    .collect();
                tables.insert((store, name.to_owned()), deps);
                name.to_owned()
            } else if sql.starts_with("CREATE VIEW ") || sql.starts_with("CREATE TRIGGER ") {
                name.to_owned()
            } else {
                let (_, target) = sql
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .split_once(" ON ")
                    .map(|(a, b)| (a.to_owned(), identifier(b).to_owned()))
                    .expect("Missing index owner");
                target
            };
            inputs.push((store, object, sql));
        }
    }
    let source = rusqlite::Connection::open_in_memory().unwrap();
    source.execute_batch(school::SCHEMA).unwrap();
    let mut catalog = String::from("const TABLES:&[Table]=&[\n");
    let mut watched = String::new();
    let mut capture = BTreeMap::new();
    let mut owned = BTreeMap::<&str, BTreeSet<(&str, String)>>::new();
    let mut mapped = BTreeSet::new();
    for line in OWNERSHIP.lines().skip(1) {
        let f: Vec<_> = line.split(',').collect();
        assert_eq!(f.len(), 7);
        let pair = (f[0], f[2].to_owned());
        assert!(
            tables.contains_key(&pair) && mapped.insert(pair.clone()),
            "Unknown or duplicate table {pair:?}"
        );
        for owner in f[3].split('|') {
            owned.entry(owner).or_default().insert(pair.clone());
        }
    }
    assert_eq!(mapped.len(), tables.len(), "Update the storage inventory");
    let local = owned.remove("Per producer").unwrap();
    // Bind each row codec to a reviewed table and its non-generated columns.
    // The runtime never accepts table names or SQL supplied by a peer.
    let mut sorted = BTreeSet::new();
    while sorted.len() < tables.keys().filter(|(src, _)| *src == "school").count() {
        let before = sorted.len();
        for ((src, name), parents) in &tables {
            if *src != "school"
                || sorted.contains(name)
                || !parents.iter().all(|p| sorted.contains(p))
            {
                continue;
            }
            sorted.insert(name.clone());
            let entry = ("school", name.clone());
            if local.contains(&entry) {
                continue;
            }
            let authority = owned
                .iter()
                .find(|(_, set)| set.contains(&entry))
                .unwrap()
                .0;
            let mut stmt = source
                .prepare("SELECT name FROM pragma_table_info(?) ORDER BY cid")
                .unwrap();
            let cols = stmt
                .query_map([name], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            let all = source
                .prepare("SELECT name FROM pragma_table_xinfo(?) ORDER BY cid")
                .unwrap()
                .query_map([name], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert!(
                !cols.is_empty()
                    && cols
                        .iter()
                        .all(|c| c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
            );
            let mut key = source
                .prepare("SELECT name FROM pragma_table_info(?) WHERE pk>0 ORDER BY pk")
                .unwrap()
                .query_map([name], |row| row.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            if key.is_empty() {
                key=source.prepare("SELECT c.name FROM pragma_index_info((SELECT name FROM pragma_index_list(?) WHERE origin='u' ORDER BY seq DESC LIMIT 1)) c ORDER BY seqno").unwrap().query_map([name],|row|row.get::<_,String>(0)).unwrap().collect::<Result<Vec<_>,_>>().unwrap();
            }
            let mut triggers = String::new();
            let args = |fields: &[String], alias: &str| {
                fields
                    .iter()
                    .map(|c| format!("{alias}.{c}"))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            for (verb, before, after) in [
                (
                    "INSERT",
                    "NULL".into(),
                    format!("json_array({})", args(&cols, "NEW")),
                ),
                (
                    "UPDATE",
                    format!("json_array({})", args(&key, "OLD")),
                    format!("json_array({})", args(&cols, "NEW")),
                ),
                (
                    "DELETE",
                    format!("json_array({})", args(&key, "OLD")),
                    "NULL".into(),
                ),
            ] {
                triggers.push_str(&format!("CREATE TRIGGER IF NOT EXISTS record_{name}_{verb} AFTER {verb} ON {name} WHEN EXISTS(SELECT 1 FROM object_recording) BEGIN INSERT INTO object_changes(entry) VALUES(json_array('{name}',{before},{after})); END;\n"));
            }
            capture.insert(name.clone(), triggers);
            catalog.push_str(&format!("Table{{name:{name:?},authority:Owner::{authority},cols:&{cols:?},all:&{all:?},keys:&{key:?}}},\n"));
            // The source never invalidates the writer's own projection when
            // receiving a delta. A school command can invalidate all readers.
            let consumers = match (*authority, name.as_str()) {
                ("School", _)
                | (
                    _,
                    "teacher_assignments"
                    | "lessons"
                    | "assessment_events"
                    | "subject_matters"
                    | "account_languages"
                    | "notification_settings",
                ) => "1",
                ("Conversation", _) => {
                    "substr(target,4) LIKE '{\"schoolNotifications\":%' OR substr(target,4) LIKE '{\"schoolAnalytics\":%'"
                }
                ("SchoolNotifications", _) => {
                    "substr(target,4) LIKE '{\"schoolNotifications\":%' OR substr(target,4) LIKE '{\"schoolAnalytics\":%'"
                }
                (_, "fee_runs") => {
                    "substr(target,4) LIKE '{\"schoolFinance\":%' OR substr(target,4) LIKE '{\"schoolAnalytics\":%'"
                }
                _ => "substr(target,4) LIKE '{\"schoolAnalytics\":%'",
            };
            for action in ["INSERT", "UPDATE", "DELETE"] {
                // Discipline edits, takeovers and follow-ups originate at School.
                // Use a separate trigger so existing databases gain the watch too.
                if name == "teacher_workflow_states" {
                    let row = if action == "DELETE" { "OLD" } else { "NEW" };
                    watched.push_str(&format!(r#"CREATE TRIGGER IF NOT EXISTS watch_discipline_{action} AFTER {action} ON teacher_workflow_states WHEN {row}.workflow='discipline' AND NOT EXISTS(SELECT 1 FROM object_applying) BEGIN UPDATE object_subscriptions SET dirty=1 WHERE scope='school' AND substr(target,4) LIKE '{{"schoolYear":%'; END;
"#));
                }
                watched.push_str(&format!("CREATE TRIGGER IF NOT EXISTS watch_{name}_{action} AFTER {action} ON {name} BEGIN INSERT INTO object_versions(resource,revision) VALUES('{name}',1) ON CONFLICT(resource) DO UPDATE SET revision=revision+1; UPDATE object_subscriptions SET dirty=1 WHERE scope='school' AND target NOT IN (SELECT source FROM object_applying) AND ({consumers}); END;\n"));
            }
        }
        assert!(sorted.len() > before, "Cyclic school table references")
    }
    catalog.push_str("];\n");
    fs::write(out.join("tables.rs"), catalog).unwrap();
    watched.push_str("CREATE TRIGGER IF NOT EXISTS billing_jobs AFTER INSERT ON fee_runs WHEN NOT EXISTS (SELECT 1 FROM object_applying) BEGIN INSERT INTO object_jobs VALUES ('billing',1) ON CONFLICT(kind) DO UPDATE SET token=token+1; END;\n");
    watched.push_str("CREATE TRIGGER IF NOT EXISTS disposal_before_bind BEFORE INSERT ON attachments WHEN EXISTS (SELECT 1 FROM object_disposals WHERE key=NEW.doc->>'$.storageKey') BEGIN SELECT RAISE(ABORT,'Object disposal pending'); END;\n");
    fs::write(out.join("watch.sql"), watched).unwrap();
    for (owner, mut selected) in owned {
        let mut add = |store: &'static str, names: &'static str| {
            for name in names.split_whitespace() {
                selected.insert((store, name.to_string()));
            }
        };
        match owner {
            "Account" => add(
                "platform",
                "account_languages initial_language changed_language membership_language",
            ),
            "Platform" => add(
                "platform",
                "diagnostic_jobs job_projections membership_index language_outbox initial_language changed_language membership_language",
            ),
            "Identifier" | "DeliveryLimiter" => {}
            // Only the thread, its journal and the durable projection outbox.
            "Conversation" => add("school", "command_receipts command_audit"),
            _ => {
                // Local authorization inputs and versioned reference rows. This
                // includes the tables needed by the shared eligibility views.
                add(
                    "school",
                    "school years profiles classes students enrollments guardians guardian_links staff_members staff_roles teachers staff_assignments permission_profiles permission_bindings permission_manuals permission_defaults permission_assignments teacher_assignments subjects class_subjects subject_enrollments enrolled_families teaching_relationships participation_windows",
                );
                match owner {
                    "SchoolYear" => add(
                        "school",
                        "attachments detached_files resource_allocations document_numbers family_papers incidents incident_participants disciplinary_actions applied_discipline dashboard_incidents dashboard_discipline notification_settings notification_outbox message_deliveries dispatch_leases account_languages reminder_changes push_devices academic_disciplines subject_categories grade_levels grade_scales student_annual_profiles placement_statuses school_resources feedback_forms period_definitions academic_periods dashboard_grading dashboard_reports dashboard_events grade_scores",
                    ),
                    "SchoolFinance" => add(
                        "school",
                        "placement_statuses student_annual_profiles dashboard_dues dashboard_receipts",
                    ),
                    "SchoolNotifications" => add(
                        "school",
                        "conversations conversation_reads conversation_notes",
                    ),
                    "School" => add(
                        "school",
                        "dashboard_incidents dashboard_discipline dashboard_photo_queue",
                    ),
                    "SchoolAnalytics" => {}
                    _ => panic!("Unknown owner {owner}"),
                }
                if matches!(
                    owner,
                    "SchoolFinance" | "SchoolNotifications" | "SchoolYear"
                ) {
                    add(
                        "school",
                        "documents notification_outbox notification_settings message_deliveries account_languages dispatch_leases push_devices reminder_changes feedback_outbox placement_statuses student_annual_profiles academic_disciplines grade_levels subject_categories school_resources academic_periods period_definitions",
                    );
                }
                if owner == "SchoolAnalytics" {
                    add(
                        "school",
                        "academic_periods period_definitions grade_levels grade_scales academic_disciplines subject_categories placement_statuses student_annual_profiles teacher_annual_profiles family_feedback_open family_marks family_papers family_portraits calendar_events attendance_marks attendance_sheets assessment_results report_cards incidents incident_participants applied_discipline disciplinary_actions student_notes message_deliveries notification_settings conversations conversation_notes conversation_reads",
                    );
                }
                selected.extend(local.clone());
            }
        }
        // Include FK parents recursively as local projections. An owner can
        // never satisfy its own constraints by joining another database.
        loop {
            let before = selected.len();
            for (store, name) in selected.clone() {
                if let Some(parents) = tables.get(&(store, name)) {
                    for parent in parents {
                        selected.insert((store, parent.clone()));
                    }
                }
            }
            if before == selected.len() {
                break;
            }
        }
        let names = selected
            .iter()
            .filter_map(|(s, n)| {
                (*s == "school" && tables.contains_key(&(*s, n.clone()))).then_some(n.as_str())
            })
            .collect::<Vec<_>>()
            .join(" ");
        let mut schema = INFRA.to_owned();
        if matches!(
            owner,
            "SchoolYear" | "SchoolFinance" | "SchoolNotifications" | "SchoolAnalytics"
        ) {
            // A reader copies every School version, even for tables it lacks.
            // Before adding one to an existing database, forget its version
            // and expire the lease so the next request loads the rows.
            let missing = format!(
                "resource IN ('{}') AND resource NOT IN (SELECT name FROM sqlite_master WHERE type='table')",
                names.replace(' ', "','")
            );
            schema.push_str(&format!("UPDATE object_leases SET until_ms=0,payload=NULL WHERE scope='school' AND EXISTS (SELECT 1 FROM object_versions WHERE {missing});\nDELETE FROM object_versions WHERE {missing};\n"));
        }
        fs::write(out.join(format!("{owner}.tables")), names).unwrap();
        for (store, name, sql) in &inputs {
            if selected.contains(&(*store, name.clone())) {
                schema.push_str(sql);
            }
        }
        if matches!(
            owner,
            "SchoolYear" | "SchoolFinance" | "SchoolNotifications" | "Conversation"
        ) {
            for (store, name) in &selected {
                if *store == "school"
                    && let Some(triggers) = capture.get(name)
                {
                    schema.push_str(triggers);
                }
            }
        }
        if owner == "School" {
            // School also serves cross-year queries and checks shared FK
            // dependencies. Bootstrap the read copies separately and only
            // create each index and trigger once.
            let mut projections = String::new();
            for (store, name, sql) in &inputs {
                if *store == "school" && !selected.contains(&(*store, name.clone())) {
                    projections.push_str(sql);
                }
            }
            fs::write(out.join("school_projections.sql"), projections).unwrap();
            schema.push_str(UPLOADS);
        }
        if owner == "DeliveryLimiter" {
            schema.push_str(include_str!("src/partition/whatsapp.sql"));
            schema.push_str("CREATE TABLE IF NOT EXISTS quota_attempts(attempt TEXT PRIMARY KEY,starts INTEGER NOT NULL);CREATE INDEX IF NOT EXISTS quota_time ON quota_attempts(starts);");
        }
        if owner == "Platform" {
            schema.push_str(include_str!("src/partition/platform.sql"));
        }
        fs::write(out.join(format!("{owner}.sql")), schema).unwrap();
    }
}
