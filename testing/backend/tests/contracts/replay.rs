//! Run real handlers against each fixed request snapshot on either SQLite driver.
use edaya_foundation::{Database, FixtureSql};
use edaya_school::domain::{Instant, Result, communications::DeliveryMethods};
use edaya_sqlite::{SCHEMA, partition::Owner, platform};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const SECRET: &str = "test-fixture-invitation-material-only";
fn column(name: &str) -> String {
    assert!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
    format!("\"{name}\"")
}
fn arrange(db: &Database, changes: &Value, columns: &mut BTreeMap<String, Vec<String>>) {
    let Some(changes) = changes.as_object() else {
        return;
    };
    for (table, delta) in changes {
        // Deltas describe independent table snapshots. A delete followed by
        // a replacement must not erase unchanged children. Deferring foreign
        // keys alone still executes ON DELETE CASCADE in Durable Objects.
        let children: &[&str] = match table.as_str() {
            "platform_jobs" => &["retryable_sources", "school_retries"],
            "retryable_sources" => &["school_retries"],
            "permission_profiles" => &["permission_bindings"],
            "staff_members" => &[
                "permission_bindings",
                "permission_assignments",
                "permission_defaults",
                "permission_manuals",
            ],
            "profile_invitations" => &["invitation_locales"],
            _ => &[],
        };
        let table = column(table);
        let cols = columns
            .entry(table.clone())
            .or_insert_with(|| edaya_foundation::columns(db, &table));
        assert!(!cols.is_empty(), "Missing table {table}");
        let names = cols.iter().map(|c| column(c)).collect::<Vec<_>>();
        let delete = format!(
            "DELETE FROM {table} WHERE {}",
            names
                .iter()
                .map(|n| format!("{n} IS ?"))
                .collect::<Vec<_>>()
                .join(" AND ")
        );
        let insert = format!(
            "INSERT INTO {table} ({}) VALUES ({})",
            names.join(","),
            vec!["?"; cols.len()].join(",")
        );
        for (i, sql) in [delete, insert].iter().enumerate() {
            let rows = delta[i].as_array().unwrap();
            if rows.is_empty() {
                continue;
            }
            if i == 0 {
                for child in children {
                    db.execute_batch(&format!(
                        "CREATE TABLE saved_{child} AS SELECT * FROM {child}"
                    ))
                    .unwrap();
                }
            }
            for row in rows {
                let args = cols.iter().map(|key| &row[key]).collect();
                assert_eq!(
                    edaya_foundation::execute_values(db, sql, args),
                    1,
                    "{table}"
                );
            }
            if i == 0 {
                for child in children {
                    db.execute_batch(&format!(
                        "INSERT INTO {child} SELECT * FROM saved_{child}
                        WHERE id NOT IN (SELECT id FROM {child}); DROP TABLE saved_{child};"
                    ))
                    .unwrap();
                }
            }
        }
    }
}
pub fn difference(expected: &Value, actual: &Value) -> Option<String> {
    if expected == actual
        || expected == "$text" && actual.as_str().is_some_and(|s| !s.is_empty())
        || expected == "$keyPrefix"
            && actual
                .as_str()
                .is_some_and(|s| s.starts_with("s2s_live_") && s.len() == 17)
        || (expected.is_number() && actual.is_number() && expected.as_f64() == actual.as_f64())
    {
        return None;
    }
    match (expected, actual) {
        (Value::Object(a), Value::Object(b))
            if a.len() == b.len() && a.keys().all(|k| b.contains_key(k)) =>
        {
            a.iter()
                .find_map(|(k, v)| difference(v, &actual[k]).map(|d| format!("{k}/{d}")))
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (v, w))| difference(v, w).map(|d| format!("{i}/{d}"))),
        _ => Some(format!(
            "expected {}, got {}",
            expected.to_string().chars().take(62).collect::<String>(),
            actual.to_string().chars().take(62).collect::<String>()
        )),
    }
}
pub fn contracts(
    database: Option<&str>,
    mut school: impl FnMut(
        &Database,
        edaya_http::SchoolRequest,
        Instant,
        DeliveryMethods,
    ) -> Option<Result<Value>>,
) -> Vec<u16> {
    let split = database.is_none();
    let mut statuses = Vec::new();
    let mut selected = false;
    let mut db = Database::open_in_memory().unwrap();
    let mut platform = false;
    let mut phone = false;
    let mut columns = BTreeMap::new();
    let mut errors = vec![];
    let mut paths = BTreeSet::new();
    for (index, line) in include_str!("../../fixtures/contracts/dispatch.jsonl")
        .lines()
        .enumerate()
    {
        if !selected && !line.starts_with("{\"database\":") {
            continue;
        }
        let mut case: Value = serde_json::from_str(line).unwrap();
        if let Some(header) = case["database"].as_str() {
            selected = database.is_none_or(|id| id == header);
            if !selected {
                continue;
            }
            db = Database::open_in_memory().unwrap();
            columns.clear();
            platform = case["platform"] == true;
            phone = case["phone"] == true;
            db.execute_batch(if platform { platform::SCHEMA } else { SCHEMA })
                .unwrap();
            if split && !platform {
                db.execute_batch(Owner::School.schema()).unwrap();
            }
            continue;
        }
        // Deltas may name child tables before their parents. Enable normal
        // constraints again before dispatching any handler.
        if case.get("changes").is_some() {
            db.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
            arrange(&db, &case["changes"], &mut columns);
        }
        if case.get("request").is_none() {
            continue;
        }
        db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        let now =
            edaya_school::domain::Instant::from_timestamp_millis(case["time"].as_i64().unwrap())
                .unwrap();
        let req = case["request"].take();
        let path = req["path"].as_str().unwrap().to_owned();
        let result = edaya_foundation::rollback(&db, |tx| {
            if platform {
                let store = platform::PlatformStore::new(FixtureSql(tx));
                let input = serde_json::from_value(req).unwrap();
                return Some(
                    if path.starts_with("/core/platform/creation-invitations/") {
                        edaya_http::invitation::dispatch(&store, input, Some(SECRET), now)
                    } else {
                        edaya_http::platform::dispatch(&store, input, now)
                    },
                );
            }
            let req: edaya_http::SchoolRequest = serde_json::from_value(req).unwrap();
            if let Some(seed) = case.get("initialize") {
                let school: edaya_sqlite::InitialSchool =
                    serde_json::from_value(seed.clone()).unwrap();
                school.initialize(&FixtureSql(tx)).unwrap();
            }
            let mut methods = edaya_school::domain::communications::DeliveryMethods::default();
            if phone {
                methods = serde_json::from_str(
                    r#"{"business":["sms","whatsapp"],"invitation":["sms","whatsapp"]}"#,
                )
                .unwrap();
            }
            methods.email = true;
            school(tx, req, now, methods)
        });
        let Some(result) = result else {
            continue;
        };
        let (status, body) = edaya_http::response(result);
        statuses.push(status);
        if case["status"] != status {
            errors.push(format!(
                "{} {} {} != {status} {}",
                index + 1,
                path,
                case["status"],
                body["code"]
            ));
        } else if let Some(d) = difference(&case["expected"], &body) {
            errors.push(format!("{} {} diff {d}", index + 1, path));
        } else if status == 200 {
            paths.insert(path);
        }
    }
    assert!(!paths.is_empty(), "Empty dispatch suite");
    eprintln!("{} successful request paths", paths.len());
    assert!(
        errors.is_empty(),
        "{} mismatches:\n{}",
        errors.len(),
        errors
            .iter()
            .take(if split { 120 } else { 10 })
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    statuses
}
