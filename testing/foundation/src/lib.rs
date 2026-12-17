//! Local-only dual-target harness. The deployable Worker has no dependency on it.
#![forbid(unsafe_code)]
extern crate self as edaya_foundation;
pub use edaya_scenario::scenario;
#[path = "../../application/tests/common/mod.rs"]
pub mod common;
use edaya_school::domain::{self, Error};
use std::cell::RefCell;

thread_local! {
    static OBSERVATIONS: RefCell<Vec<serde_json::Value>> = const { RefCell::new(Vec::new()) };
}

/// Report stable public outcomes. Leave generated IDs, credentials and timestamps
/// inside the case, where their relationships are asserted directly.
pub fn observe(value: serde_json::Value) {
    OBSERVATIONS.with_borrow_mut(|values| values.push(value));
}

fn run(check: impl FnOnce()) -> String {
    OBSERVATIONS.take();
    check();
    serde_json::json!({"passed":true,"observations": OBSERVATIONS.take()}).to_string()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn native_case(check: impl FnOnce()) {
    let report = run(check);
    if let Some(dir) = std::env::var_os("EDAYA_BEHAVIOR_REPORT") {
        let thread = std::thread::current();
        let name = thread.name().expect("libtest name");
        std::fs::write(
            std::path::PathBuf::from(dir).join(format!("{name}.json")),
            report,
        )
        .unwrap();
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use edaya_sqlite_native::Native as FixtureSql;

fn completed<T>(value: domain::Result<T>) -> domain::Result<T> {
    // Exclude unstable conflict details. A committed denial (such as the
    // failed OTP attempt counter) is correctly observed as a commit.
    let status = match &value {
        Ok(_) => "commit",
        Err(Error::Conflict(code, _) | Error::Invalid(code)) => code,
        Err(Error::Storage) => "storage",
        Err(Error::Forbidden) => "forbidden",
        Err(Error::Unauthorized) => "unauthorized",
        Err(Error::Suspended) => "suspended",
        Err(Error::Missing) => "missing",
        Err(Error::DroppedSubjects(_)) => "droppedSubjects",
    };
    observe(serde_json::json!({"transaction":status}));
    value
}

#[cfg(not(target_arch = "wasm32"))]
pub fn transaction<T>(
    db: &mut Database,
    f: impl FnOnce(FixtureSql) -> domain::Result<T>,
) -> domain::Result<T> {
    completed(edaya_sqlite_native::transaction(db, f))
}

#[cfg(not(target_arch = "wasm32"))]
pub use rusqlite::{Connection as Database, params};

#[cfg(not(target_arch = "wasm32"))]
fn transact<T>(db: &Database, f: impl FnOnce(&Database) -> (T, bool)) -> T {
    let tx = db.unchecked_transaction().unwrap();
    let (result, commit) = f(&tx);
    if commit {
        tx.commit().unwrap();
    } else {
        tx.rollback().unwrap();
    }
    result
}

pub fn atomic<T>(
    db: &Database,
    f: impl FnOnce(&Database) -> domain::Result<T>,
) -> domain::Result<T> {
    completed(transact(db, |tx| {
        let result = f(tx);
        let commit = result.is_ok();
        (result, commit)
    }))
}

/// Request snapshots always roll back, including successful mutations.
pub fn rollback<T>(db: &Database, f: impl FnOnce(&Database) -> T) -> T {
    transact(db, |tx| (f(tx), false))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn columns(db: &Database, table: &str) -> Vec<String> {
    db.prepare(&format!("PRAGMA table_info({table})"))
        .unwrap()
        .query_map([], |row| row.get(1))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn execute_values(db: &Database, sql: &str, args: Vec<&serde_json::Value>) -> usize {
    use rusqlite::types::Value as Param;
    let values = args.into_iter().map(|v| match v {
        serde_json::Value::String(s) => Param::Text(s.clone()),
        serde_json::Value::Null => Param::Null,
        serde_json::Value::Number(n) => n
            .as_i64()
            .map(Param::Integer)
            .unwrap_or_else(|| Param::Real(n.as_f64().unwrap())),
        _ => panic!("Unsupported SQL value"),
    });
    db.execute(sql, rusqlite::params_from_iter(values)).unwrap()
}

#[cfg(target_arch = "wasm32")]
mod cloudflare;
#[cfg(target_arch = "wasm32")]
use cloudflare::transact;
#[cfg(target_arch = "wasm32")]
pub use cloudflare::{Database, FixtureSql, columns, execute_values, transaction};

#[cfg(target_arch = "wasm32")]
#[path = "../../backend/tests/dispatch.rs"]
mod dispatch;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub struct Cases;

#[cfg(target_arch = "wasm32")]
#[path = "../../application/tests/access.rs"]
mod access;
#[cfg(target_arch = "wasm32")]
#[path = "../../application/tests/administration.rs"]
mod administration;
#[cfg(target_arch = "wasm32")]
#[path = "../../application/tests/effects.rs"]
mod effects;
#[cfg(target_arch = "wasm32")]
#[path = "../../application/tests/identity.rs"]
mod identity;
#[cfg(target_arch = "wasm32")]
#[path = "../../application/tests/school.rs"]
mod school;
#[cfg(target_arch = "wasm32")]
#[path = "../../backend/tests/sqlite/main.rs"]
mod sqlite;
#[cfg(target_arch = "wasm32")]
#[path = "../../backend/tests/standalone_identity.rs"]
mod standalone_identity;
#[cfg(target_arch = "wasm32")]
#[path = "../../application/tests/workflows.rs"]
mod workflows;
