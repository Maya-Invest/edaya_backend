//! Execute the same repository SQL against a native connection or transaction.
#![forbid(unsafe_code)]

use edaya_school::domain::{Error, Result};
use edaya_sqlite::Sql;
use rusqlite::{Connection, params_from_iter};

pub struct Native<'a>(pub &'a Connection);

impl Sql for Native<'_> {
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        self.0
            .prepare(sql)
            .map_err(|_| Error::Storage)?
            .query_map(params_from_iter(args), |row| row.get(0))
            .map_err(|_| Error::Storage)?
            .collect::<rusqlite::Result<_>>()
            .map_err(|_| Error::Storage)
    }
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()> {
        self.0
            .execute(sql, params_from_iter(args))
            .map(|_| ())
            .map_err(|_| Error::Storage)
    }
}

/// Repository borrows cannot escape the closure. The outer result controls
/// rollback. A committed denial (e.g. a failed proof counter) is an inner result.
pub fn transaction<T>(
    connection: &mut Connection,
    operation: impl FnOnce(Native<'_>) -> Result<T>,
) -> Result<T> {
    let tx = connection.transaction().map_err(|_| Error::Storage)?;
    let value = operation(Native(&tx))?;
    tx.commit().map_err(|_| Error::Storage)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_query_bindings_and_row_types_return_storage_errors() {
        let conn = Connection::open_in_memory().unwrap();
        let db = Native(&conn);
        for sql in ["SELECT doc FROM absent", "SELECT ?1", "SELECT 1"] {
            assert!(
                matches!(db.documents(sql, &[]), Err(Error::Storage)),
                "{sql}"
            );
        }
    }
}
