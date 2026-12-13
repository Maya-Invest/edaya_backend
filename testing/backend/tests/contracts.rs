//! Regression cases use synthetic, transaction-local database preconditions.
//! Roll back after every dispatch. A failed write cannot influence later cases.
use edaya_sqlite::{SCHEMA, Store, platform};
use edaya_sqlite_native::Native;
use rusqlite::{Connection, params_from_iter, types::Value as SqlValue};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader},
};

const SECRET: &str = "test-fixture-invitation-material-only";
fn column(name: &str) -> String {
    assert!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
    format!("\"{name}\"")
}
fn sql_value(v: &Value) -> SqlValue {
    match v {
        Value::String(s) => SqlValue::Text(s.clone()),
        Value::Null => SqlValue::Null,
        Value::Number(n) => n
            .as_i64()
            .map(SqlValue::Integer)
            .unwrap_or_else(|| SqlValue::Real(n.as_f64().unwrap())),
        _ => panic!("Unsupported SQL value"),
    }
}
fn arrange(db: &Connection, changes: &Value, columns: &mut BTreeMap<String, Vec<String>>) {
    let Some(changes) = changes.as_object() else {
        return;
    };
    for (table, delta) in changes {
        let table = column(table);
        let cols = columns.entry(table.clone()).or_insert_with(|| {
            db.prepare(&format!("PRAGMA table_info({table})"))
                .unwrap()
                .query_map([], |row| row.get(1))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        });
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
            for row in delta[i].as_array().unwrap() {
                let params = params_from_iter(cols.iter().map(|key| sql_value(&row[key])));
                assert_eq!(
                    db.execute(sql, params)
                        .unwrap_or_else(|e| panic!("{table}: {e}")),
                    1,
                    "{table}"
                );
            }
        }
    }
}
fn difference(expected: &Value, actual: &Value) -> Option<String> {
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
#[test]
fn match_object_fields_by_name_and_array_items_in_order() {
    use serde_json::json;

    let expected = json!({"id":"$text", "items":[1, 2]});
    for (actual, matches) in [
        (json!({"items":[1, 2], "id":"abc"}), true),
        (json!({"items":[2, 1], "id":"abc"}), false),
        (json!({"items":[1, 2], "id":""}), false),
        (json!({"items":[1, 2], "other":"abc"}), false),
        (json!({"items":[1, 2], "id":"abc", "extra":null}), false),
    ] {
        assert_eq!(
            difference(&expected, &actual).is_none(),
            matches,
            "{actual}"
        );
    }
}

#[test]
fn school_and_platform_contracts() {
    let mut db = Connection::open_in_memory().unwrap();
    let mut platform = false;
    let mut phone = false;
    let mut columns = BTreeMap::new();
    let mut errors = vec![];
    let mut paths = BTreeSet::new();
    let input = std::fs::File::open("fixtures/contracts/dispatch.jsonl").unwrap();
    for (index, line) in BufReader::new(input).lines().enumerate() {
        let mut case: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if case.get("database").is_some() {
            db = Connection::open_in_memory().unwrap();
            columns.clear();
            platform = case["platform"] == true;
            phone = case["phone"] == true;
            db.execute_batch(if platform { platform::SCHEMA } else { SCHEMA })
                .unwrap();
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
        let tx = db.transaction().unwrap();
        let now =
            edaya_school::domain::Instant::from_timestamp_millis(case["time"].as_i64().unwrap())
                .unwrap();
        let req = case["request"].take();
        let path = req["path"].as_str().unwrap().to_owned();
        let result = if platform {
            let store = platform::PlatformStore::new(Native(&tx));
            let input = serde_json::from_value(req).unwrap();
            if path.starts_with("/core/platform/creation-invitations/") {
                edaya_http::invitation::dispatch(&store, input, Some(SECRET), now)
            } else {
                edaya_http::platform::dispatch(&store, input, now)
            }
        } else {
            let req: edaya_http::SchoolRequest = serde_json::from_value(req).unwrap();
            if let Some(seed) = case.get("initialize") {
                let school: edaya_sqlite::InitialSchool =
                    serde_json::from_value(seed.clone()).unwrap();
                school.initialize(&Native(&tx)).unwrap();
            }
            let repo = Store::open(Native(&tx), &req.school).unwrap();
            let mut methods = edaya_school::domain::communications::DeliveryMethods::default();
            if phone {
                methods = serde_json::from_str(
                    r#"{"business":["sms","whatsapp"],"invitation":["sms","whatsapp"]}"#,
                )
                .unwrap();
            }
            methods.email = true;
            edaya_http::with_delivery(&repo, req, now, Some(SECRET), methods)
        };
        let (status, body) = edaya_http::response(result);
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
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
