//! Durable Object constructors apply their schema whenever an object wakes.
use edaya_sqlite::{SCHEMA, identity, platform};
use rusqlite::Connection;

#[test]
fn all_namespaces_can_reopen_populated_storage() {
    for (schema, insert, read) in [
        (
            SCHEMA,
            r#"INSERT INTO years(doc) VALUES ('{"id":"existing"}')"#,
            "SELECT id FROM years",
        ),
        (
            platform::SCHEMA,
            r#"INSERT INTO operators(doc) VALUES ('{"id":"existing","subjectId":"operator"}')"#,
            "SELECT id FROM operators",
        ),
        (
            identity::SCHEMA,
            "INSERT INTO identity_rows VALUES ('account','existing','{}',0)",
            "SELECT key FROM identity_rows",
        ),
    ] {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(schema).unwrap();
        db.execute_batch(insert).unwrap();
        db.execute_batch(schema).unwrap();
        let value: String = db.query_row(read, [], |row| row.get(0)).unwrap();
        assert_eq!(value, "existing");
        let check: String = db
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(check, "ok");
        assert!(
            !db.prepare("PRAGMA foreign_key_check")
                .unwrap()
                .exists([])
                .unwrap()
        );
    }
}
