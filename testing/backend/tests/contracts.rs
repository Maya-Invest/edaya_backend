//! Native-only projection and partition-ownership checks on top of shared dispatch.
#[path = "contracts/replay.rs"]
mod replay;
use edaya_sqlite::Store;
use edaya_sqlite_native::Native;
use replay::{SECRET, difference};
use rusqlite::{Connection, params_from_iter, types::Value as SqlValue};
use std::collections::BTreeMap;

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

use edaya_cloudflare::routes::{self, Lead};
use edaya_sqlite::partition::{Key, Partition, Selector};
fn destination(req: &edaya_http::SchoolRequest, db: &Native<'_>) -> Option<Key> {
    let school = req.school.as_str().to_owned();
    let route = routes::resolve(&req.method, &req.path)?;
    Some(match route.owner {
        Lead::SchoolYear => {
            let selector =
                Selector::from_request(&req.path, &req.body, req.year.as_ref().map(|y| y.as_str()));
            let year = selector
                .resolve(db)
                .unwrap()
                .or_else(|| Selector::Default.resolve(db).unwrap())?;
            Key::SchoolYear(school, year)
        }
        Lead::SchoolFinance => Key::SchoolFinance(school),
        Lead::SchoolNotifications => Key::SchoolNotifications(school),
        Lead::Conversation => {
            // Historical fixture starts have a persisted random id. Use the
            // original receipt when reconstructing the receiving partition.
            let id = if let Some(id) = req.body["conversationId"].as_str() {
                id.to_string()
            } else {
                let action = if req.path.ends_with("start-teacher-conversation") {
                    "startTeacherConversation"
                } else {
                    "startConversation"
                };
                let rid = req.body["requestId"].as_str().unwrap_or_default().trim();
                edaya_sqlite::Sql::documents(
                    db,
                    "SELECT result->>'$.id' AS doc FROM command_receipts WHERE scope=?",
                    &[&edaya_sqlite::partition::thread_receipt(&(
                        &req.school,
                        &req.kind,
                        &req.actor,
                        &req.principal.subject,
                        action,
                        rid,
                    ))
                    .unwrap()],
                )
                .unwrap()
                .pop()
                .unwrap_or_else(|| "opening".into())
            };
            Key::Conversation(school, id)
        }
        Lead::SchoolAnalytics => Key::SchoolAnalytics(school),
        Lead::Worker if route.family == "composed-read" => Key::SchoolAnalytics(school),
        _ => return None,
    })
}

#[test]
fn partitioned_contracts() {
    let mut owners = BTreeMap::new();
    replay::contracts(None, |tx, req, now, methods| {
        let path = req.path.clone();
        let source = Native(tx);
        let address = Key::School(req.school.as_str().to_owned());
        let key = destination(&req, &source)?;
        let owner = key.owner();
        let db = owners.entry(owner.binding()).or_insert_with(|| {
            let c = Connection::open_in_memory().unwrap();
            c.execute_batch(owner.schema()).unwrap();
            c
        });
        let partition = db.transaction().unwrap();
        let db = Native(&partition);
        let snapshot = Partition::open(&source, &address)
            .unwrap()
            .school_snapshot(&key, true)
            .unwrap_or_else(|e| panic!("{path} snapshot {e:?}"));
        let receiver = Partition::open(&db, &key).unwrap();
        if let Err(e) = receiver.install_school(&snapshot) {
            panic!("{path} install {e:?}");
        }
        // The fixture describes an already-running owner, including
        // prior command decisions. These are not School reference data.
        for table in ["command_receipts", "command_audit", "command_outbox"] {
            if matches!(key, Key::Conversation(..)) && table == "command_outbox" {
                continue;
            }
            let mut statement = tx.prepare(&format!("SELECT * FROM {table}")).unwrap();
            let n = statement.column_count();
            let fields = vec!["?"; n].join(",");
            let sql = format!("INSERT INTO {table} VALUES ({fields})");
            let mut insert = partition.prepare(&sql).unwrap();
            let mut rows = statement.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                let params = (0..n).map(|i| row.get::<_, SqlValue>(i).unwrap());
                insert.execute(params_from_iter(params)).unwrap();
            }
        }
        receiver.start_changes().unwrap();
        let result = if let Key::Conversation(_, id) = &key {
            let inbox = Store::open(&source, &req.school).unwrap();
            let thread = Store::for_thread(&db, &key).unwrap();
            edaya_http::AuthorizedThread::prepare(&inbox, req, id, now)
                .and_then(|action| action.execute(&thread))
        } else {
            let repo = Store::open(Native(&partition), &req.school).unwrap();
            edaya_http::with_delivery(&repo, req, now, Some(SECRET), methods)
        };
        if result.is_ok() {
            let t = now.timestamp_millis();
            receiver.publish_changes(t).unwrap();
            if let Some(delivery) = receiver.claim(t).unwrap() {
                Partition::open(&source, &address)
                    .unwrap()
                    .project_changes(&delivery.event)
                    .unwrap_or_else(|e| panic!("{path} projection {e:?}"));
            }
        }
        Some(result)
    });
}
