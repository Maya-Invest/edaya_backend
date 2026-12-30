//! Classify access paths, not SQLite's entire human-readable plan. An index
//! walk is still a scan, even when SQLite says USING COVERING INDEX.
pub(super) fn reviewed(path: &str, sql: &str, detail: &str) -> bool {
    if detail.contains("AUTOMATIC ") {
        // Materialized projections have no persistent indexes of their own.
        let source = detail.split_whitespace().nth(1).unwrap();
        return matches!(
            (path, source),
            ("school/communications/announcements.rs", "membership")
                | (
                    "school/read_models/dashboard.rs",
                    "active" | "a" | "f" | "g" | "i"
                )
                | ("school/read_models/home.rs", "p")
        );
    }
    let scoped = sql.contains(" WHERE ") || sql.contains(" JOIN ");
    if detail.contains("TEMP B-TREE FOR ORDER BY") && !scoped {
        return false; // an unfiltered single-table list must arrive in order
    }
    let Some(scan) = detail.strip_prefix("SCAN ") else {
        return true;
    };
    let source = scan.split_whitespace().next().unwrap();
    if detail.contains("VIRTUAL TABLE")
        || source.starts_with("(subquery-")
        || scan == "CONSTANT ROW"
    {
        return true;
    }
    if sql.starts_with("DELETE ") || sql.starts_with("UPDATE ") || sql.starts_with("INSERT ") {
        return (path == "fixtures/demo.rs" && sql == format!("DELETE FROM {source}"))
            || (source == "school" && sql.starts_with("UPDATE school SET doc="));
    }
    // A request for every row, an unfiltered count, or the head of a queue.
    if !scoped {
        return true;
    }
    match path {
        // Provisioning compares the manifest of every year in school order.
        "runtime/onboarding.rs" => {
            source == "y"
                && sql.ends_with("FROM years y WHERE ?1='' OR y.id=?1 ORDER BY y.id")
                && detail.contains("sqlite_autoindex_years_1")
        }
        // Recovery runs once in an empty Conversation database. The source
        // seeks one unique id. Reject any other row before committing it.
        "partition/reference/installation.rs" => {
            source == "conversations"
                && sql == "SELECT id AS doc FROM conversations WHERE id<>? OR school<>? LIMIT 1"
        }
        "partition/selector.rs" => {
            source == "years"
                && sql.ends_with("SELECT id FROM years ORDER BY rowid LIMIT 1) LIMIT 1")
        }
        "generated" => generated(sql, source, detail),
        "platform/administration.rs" => match source {
            "organizations" => {
                sql.contains("instr(search,") && detail.contains("organization_time")
            }
            "tenants" => sql.contains("count(*) FROM tenants"),
            _ => false,
        },
        "platform/projections.rs" => {
            matches!(source, "q" | "r") && sql.contains("ORDER BY") && sql.ends_with("LIMIT 1")
        }
        // Membership of a nested array in a small settings/profile catalog.
        "school/academics/calendar.rs" => {
            source == "g" && sql.contains("json_each(g.doc,'$.gradingPolicies')")
        }
        "school/people/intake.rs" => match source {
            "p" => sql.contains("json_each(p.doc,'$.disciplineIds')"),
            "fee_catalog" | "fee_accounts" | "fee_charges" | "fee_payments" => {
                sql.contains(&format!("EXISTS(SELECT 1 FROM {source})"))
            }
            _ => false,
        },
        "school/academics/teaching.rs" => source == "o" && !sql.contains(" WHERE "),
        // At most one queue head per distinct file kind in the selected batch.
        "school/imports/batches.rs" => {
            source == "f"
                && sql.contains(
                    "SELECT DISTINCT doc->>'$.type' AS kind FROM import_files WHERE batch=?1",
                )
        }
        "school/communications/announcements.rs" => match source {
            "membership" | "profiles" | "r" | "a" => true,
            "teachers" | "students" | "staff_members" | "guardians" => {
                sql.contains("SELECT * FROM accounts WHERE subject IS NOT NULL")
            }
            _ => false,
        },
        "school/documents/files.rs" => match source {
            "c" => detail.contains("object_cleanup_time"),
            "attachments" => sql.contains("WHERE id NOT IN") && detail.contains("INDEX"),
            _ => false,
        },
        "school/notifications/dispatch.rs" => source == "q" && detail.contains("due_notifications"),
        "school/notifications/events.rs" => matches!(
            source,
            "commands" | "feedback" | "pending" | "reminder_changes" | "reminders"
        ),
        "school/platform/projection.rs" => source == "c" && sql.contains("LIMIT 16"),
        // These aggregates consume their scoped inputs and intermediate rows.
        "school/read_models/dashboard.rs" => match source {
            "m" => detail.contains("pending_justifications"),
            "active" | "events" | "grading" | "i" | "incidents" | "marks" | "overdue"
            | "staff_members" | "students" | "upcoming" | "visible" => true,
            _ => false,
        },
        "school/read_models/home.rs" => matches!(
            source,
            "ev" | "l" | "lessons_in_range" | "placements" | "reports"
        ),
        "school/read_models/shell.rs" => matches!(
            source,
            "students" | "teachers" | "guardians" | "staff_members"
        ),
        "school/reporting/results.rs" => matches!(source, "grouped" | "page"),
        "school/school_life/register.rs" => source == "page",
        _ => false,
    }
}

fn generated(sql: &str, source: &str, detail: &str) -> bool {
    match source {
        // Ordered feeds with no selective key. Retry eligibility depends on
        // current tenant state. Substring searches must inspect candidates.
        "j" => {
            detail.contains("diagnostic_job_feed")
                && sql.contains("WHERE retryable=?1->>'$.retryable' ORDER BY")
        }
        "tenants" => {
            sql.contains("FROM tenants WHERE 1")
                && !sql.contains(" AND id=")
                && !sql.contains(" AND organization")
                && !sql.contains(" AND active=")
        }
        "support_grants" | "support_cases" => {
            detail.contains("_feed") && !sql.contains("school_id=?")
        }
        // Empty scope is constant false. SQLite jumps over this scan.
        "c" => sql.contains("FROM facts WHERE 0"),
        // A directory total or a derived ordering needs all visible matches.
        "s" => {
            sql.contains("WITH allowed_placements AS")
                && !sql.contains("s.id IN (SELECT student FROM roster)")
        }
        "page" | "candidate" if sql.contains("WITH allowed_placements AS") => true,
        "m" | "matched" | "page" => sql.contains("WITH links AS"),
        "r" => sql.contains("WITH links AS") || record_scan(sql),
        // Count and sort only the scoped IDs and their sort keys.
        "finance_matches" => {
            sql.starts_with("WITH finance_matches AS MATERIALIZED")
                && sql.contains("ORDER BY sort_key")
                && sql.contains(" LIMIT ")
        }
        // Each scalar search CTE walks a single value within one candidate.
        "sigmas" => sql.contains("WITH RECURSIVE sigmas(done,rest) AS"),
        "substitutions" => sql.contains("WITH RECURSIVE substitutions(i,txt) AS"),
        // Complete exports of non-annual catalogs.
        _ => {
            sql.contains(&format!("FROM {source} WHERE true ORDER BY id"))
                && detail.contains("INDEX")
        }
    }
}

// Whole collections, arbitrary reporting fields and mixed Boolean filters
// can require visiting each visible record. Exact keys must still seek.
fn record_scan(sql: &str) -> bool {
    let Some((_, filter)) = sql.split_once("?2 IS NOT NULL AND (") else {
        return false;
    };
    if sql.contains("FROM enrollments r WHERE") {
        return false;
    }
    let key = filter.split_whitespace().next().unwrap();
    !matches!(
        key,
        "r.id"
            | "r.guardian"
            | "r.student"
            | "r.sheet"
            | "r.class"
            | "r.day"
            | "(r.doc->>'$.identifier')"
            | "(r.doc->>'$.globalIdentifier')"
            | "(r.doc->>'$.email')"
            | "(r.doc->>'$.subjectId')"
            | "(r.doc->>'$.phone')"
            | "(r.doc->>'$.lessonSessionId')"
            | "(r.doc->>'$.targetId')"
    )
}
