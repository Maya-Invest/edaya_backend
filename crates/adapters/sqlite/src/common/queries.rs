use crate::{Sql, Store};
use edaya_school::domain::{Error, Result};
use serde::de::DeserializeOwned;

impl<D: Sql> Store<D> {
    pub(crate) fn query<T: DeserializeOwned>(&self, sql: &str, args: &[&str]) -> Result<Vec<T>> {
        self.0
            .documents(sql, args)?
            .into_iter()
            .map(|doc| serde_json::from_str(&doc).map_err(|_| Error::Storage))
            .collect()
    }
    pub(crate) fn one<T: DeserializeOwned>(&self, sql: &str, id: &str) -> Result<T> {
        self.query(sql, &[id])?.pop().ok_or(Error::Forbidden)
    }
}
