//! SQL executor for SQLite-backed Cloudflare Durable Objects.
#![forbid(unsafe_code)]
#![cfg(target_arch = "wasm32")]

use edaya_school::domain::{self as domain, Error};
use edaya_sqlite::Sql;
use serde::Deserialize;
use std::{cell::RefCell, rc::Rc};
use worker::{SqlStorage, SqlStorageValue, State};

pub struct Driver(pub SqlStorage);
impl Driver {
    fn run(&self, sql: &str, args: &[&str]) -> domain::Result<worker::SqlCursor> {
        let values: Vec<_> = args.iter().map(|s| SqlStorageValue::from(*s)).collect();
        self.0.exec(sql, values).map_err(|_| {
            // Driver errors can include SQL or bound values.
            worker::console_error!("SQLite statement failed");
            Error::Storage
        })
    }
}
impl Sql for Driver {
    fn execute(&self, sql: &str, args: &[&str]) -> domain::Result<()> {
        self.run(sql, args).map(|_| ())
    }
    fn documents(&self, sql: &str, args: &[&str]) -> domain::Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Row {
            doc: String,
        }
        self.run(sql, args)?
            .to_array::<Row>()
            .map(|rows| rows.into_iter().map(|v| v.doc).collect())
            .map_err(|_| Error::Storage)
    }
}

/// Roll back domain errors and return a value only once the transaction has committed.
pub async fn transaction<T: 'static>(
    state: &State,
    operation: impl FnOnce(Driver) -> domain::Result<T> + 'static,
) -> domain::Result<T> {
    let storage = state.storage();
    let db = Driver(storage.sql());
    let output = Rc::new(RefCell::new(None));
    let dest = output.clone();
    let committed = storage
        .transaction(move |txn| async move {
            let result = operation(db);
            if result.is_err() {
                txn.rollback()?;
            }
            dest.replace(Some(result));
            Ok(())
        })
        .await;
    if committed.is_err() {
        return Err(Error::Storage);
    }
    output.take().unwrap_or(Err(Error::Storage))
}
