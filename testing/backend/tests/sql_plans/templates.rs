//! Expand only closed sets of SQL identifiers. Builders that accept user
//! filters are exercised through their public ports in generated.rs.
use super::{Plans, SCHEMA, inventory::Inventory};
const PEOPLE: &[&str] = &["staff_members", "teachers", "students", "guardians"];
const LABELS: &[&str] = &["academic_disciplines", "placement_statuses", "staff_roles"];
const ACCESS: &[&str] = &[
    "permission_bindings",
    "permission_manuals",
    "permission_defaults",
    "permission_assignments",
];

fn statement(text: &str) -> bool {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("--"))
        .unwrap_or("");
    matches!(
        first.split_whitespace().next(),
        Some("SELECT" | "WITH" | "INSERT" | "DELETE" | "UPDATE" | "REPLACE")
    )
}

fn generated(path: &str, sql: &str) -> bool {
    match path {
        // The partition adapter derives these statements from the writable
        // column and primary key lists of the concrete SQLite table.
        "partition/reference/selection.rs"
        | "partition/reference/installation.rs"
        | "partition/reference/publication.rs" => sql.contains("{}"),
        "school/communications/conversation.rs" => {
            sql.contains("WITH facts AS") || sql.contains("FROM visible")
        }
        "school/finance/pages.rs" => {
            sql.starts_with("WITH finance_matches AS MATERIALIZED")
                || sql.contains("f.fee,{NAME},placement.class")
                || sql.contains("r.student,{NAME},placement.class")
        }
        "school/read_models/directory.rs" => {
            sql.contains("FROM matching") || sql.contains("{class_filter}")
        }
        "school/read_models/profiles.rs" => sql.contains("{links}"),
        "school/read_models/records.rs" => sql.contains("{source}"),
        "school/documents/history.rs" => sql == "SELECT doc->'$.projection' AS doc FROM documents",
        "platform/monitoring.rs" => {
            sql == "SELECT doc FROM job_projections" || sql.ends_with("AS doc FROM platform_audit")
        }
        "school/imports/records.rs" => sql.contains("{columns}"),
        "platform/administration.rs" => sql.contains("{filter}"),
        "platform/support.rs" => sql.contains("{unresolved}"),
        _ => false,
    }
}

pub(super) fn collect(src: &Inventory, school: &Plans, platform: &Plans, identity: &Plans) {
    for db in [school, platform] {
        db.db
            .execute_batch(&src.constants["fixtures/demo.rs:MARKERS"])
            .unwrap();
    }
    for (path, literals) in &src.literals {
        for s in literals {
            let sql = s.trim();
            if sql.starts_with("{DELIVERY}") {
                let sql = sql.replace("{DELIVERY}", &src.constants["common/delivery.rs:DELIVERY"]);
                for db in [school, platform] {
                    db.add(path, &sql);
                }
                continue;
            }
            if sql.starts_with("{query}") {
                let base = literals
                    .iter()
                    .find(|s| s.starts_with("SELECT DISTINCT json_quote(e.student)"))
                    .unwrap();
                school.add(path, &sql.replace("{query}", base));
                continue;
            }
            if sql.starts_with("{PROFILE_AUDIENCE}") {
                school.add(
                    path,
                    &sql.replace(
                        "{PROFILE_AUDIENCE}",
                        &src.constants[&format!("{path}:PROFILE_AUDIENCE")],
                    ),
                );
                continue;
            }
            if !statement(sql) || generated(path, sql) {
                continue;
            }
            if matches!(
                path.as_str(),
                "partition/quota.rs" | "partition/whatsapp.rs"
            ) || (path == "runtime/partition/leases.rs" && sql.contains("system_settings"))
                || path == "runtime/access.rs" && sql.contains("membership_index")
            {
                platform.add(path, sql);
                continue;
            }
            if path == "fixtures/demo.rs" {
                match sql {
                    "DELETE FROM {table}" => {
                        for declaration in SCHEMA.lines().filter_map(|s| {
                            s.trim_start().strip_prefix("CREATE TABLE IF NOT EXISTS ")
                        }) {
                            school.add(
                                path,
                                &sql.replace(
                                    "{table}",
                                    declaration.split('(').next().unwrap().trim(),
                                ),
                            );
                        }
                    }
                    "DELETE FROM {table} WHERE school=?" => {
                        for table in [
                            "language_outbox",
                            "membership_index",
                            "profile_routes",
                            "school_watermarks",
                        ] {
                            platform.add(path, &sql.replace("{table}", table));
                        }
                    }
                    "SELECT CAST(count(*) AS TEXT) AS doc FROM {table}" => {
                        for table in [
                            "years",
                            "staff_members",
                            "teachers",
                            "guardians",
                            "students",
                            "classes",
                            "enrollments",
                            "assessment_events",
                            "report_cards",
                            "fee_payments",
                        ] {
                            school.add(path, &sql.replace("{table}", table));
                        }
                    }
                    _ if sql.contains("demo_seeds") => {
                        school.add(path, sql);
                        platform.add(path, sql);
                    }
                    _ if sql.ends_with("FROM school") || sql.contains("FROM profiles") => {
                        school.add(path, sql)
                    }
                    _ => platform.add(path, sql),
                }
                continue;
            }
            let sql = if sql.contains("{VISIBLE}") {
                let scope = if path.ends_with("/notes.rs") {
                    path
                } else {
                    "school/finance/ledger.rs"
                };
                sql.replace("{VISIBLE}", &src.constants[&format!("{scope}:VISIBLE")])
            } else {
                sql.to_owned()
            };
            if sql.contains("{table}") || sql.replace("'{}'", "").contains("{}") {
                let tables = match path.as_str() {
                    "partition/selector.rs" if sql.starts_with("SELECT year") => &[
                        "classes",
                        "academic_periods",
                        "teacher_assignments",
                        "teacher_annual_profiles",
                        "teacher_absences",
                        "calendar_events",
                    ][..],
                    "partition/selector.rs" if sql.starts_with("SELECT c.year") => &[
                        "lessons",
                        "class_subjects",
                        "assessment_events",
                        "attendance_sheets",
                        "schedules",
                        "teacher_corrections",
                        "report_cards",
                        "feedback_targets",
                    ][..],
                    "partition/selector.rs" if sql.starts_with("SELECT doc->>") => {
                        &["feedback_rounds", "report_modules"][..]
                    }
                    "school/access/permissions.rs" => ACCESS,
                    "school/onboarding/links.rs" | "school/imports/records.rs" => PEOPLE,
                    "school/people/intake.rs" if sql.starts_with("UPDATE") => &PEOPLE[..2],
                    "school/people/intake.rs" if sql.contains("$.identifier") => PEOPLE,
                    "school/people/intake.rs" => LABELS,
                    "school/finance/ledger.rs" => {
                        &["fee_payments", "fee_entries", "fee_allocations"]
                    }
                    _ => panic!("new table template: {path} {sql}"),
                };
                for table in tables {
                    let order = if *table == "fee_entries" {
                        "b.doc->>'$.recordedAt',b.rowid"
                    } else {
                        "b.id"
                    };
                    school.add(
                        path,
                        &sql.replace("{table}", table)
                            .replace("{}", table)
                            .replace("{order}", order),
                    );
                }
            } else if path.starts_with("identity/") || path.starts_with("runtime/identity/") {
                identity.add(path, &sql);
            } else if path.starts_with("platform/") || path == "runtime/platform.rs" {
                platform.add(path, &sql);
            } else {
                school.add(path, &sql);
                if path.starts_with("common/") {
                    platform.add(path, &sql);
                }
            }
        }
    }
}
