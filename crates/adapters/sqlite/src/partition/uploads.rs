//! School owns the import manifest before an R2 upload is attempted.
//! A claim prevents a delayed parser from binding an object during disposal.
use super::*;

impl<D: Sql> Partition<'_, D> {
    pub fn reserve_import(&self, batch: &str, revision: &str, at: i64) -> Result<()> {
        if !matches!(self.key, Key::School(_)) || !valid(revision) {
            return Err(Error::Forbidden);
        }
        reserve(self.db, batch, revision, at)
    }
    pub fn finish_import(&self, batch: &str, revision: &str) -> Result<()> {
        if !matches!(self.key, Key::School(_)) {
            return Err(Error::Forbidden);
        }
        finish(self.db, batch, revision)
    }
    pub fn reclaim_import(&self, at: i64) -> Result<Option<(String, String)>> {
        if !matches!(self.key, Key::School(_)) {
            return Err(Error::Forbidden);
        }
        self.one("UPDATE object_uploads SET removing=1 WHERE revision=(SELECT revision FROM object_uploads WHERE due<=? AND NOT EXISTS(SELECT 1 FROM import_files WHERE id=revision) ORDER BY due LIMIT 1) RETURNING json_array(batch,revision) AS doc",&[&at.to_string()])
    }
    pub fn import_deadline(&self) -> Result<Option<i64>> {
        self.one(
            "SELECT CAST(due AS TEXT) AS doc FROM object_uploads ORDER BY due LIMIT 1",
            &[],
        )
    }
    pub fn reclaimed_import(&self, revision: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM object_uploads WHERE revision=? AND removing=1",
            &[revision],
        )
    }
}

pub(crate) fn reserve(db: &impl Sql, batch: &str, revision: &str, at: i64) -> Result<()> {
    db.execute(
        "INSERT INTO object_uploads(revision,batch,due) VALUES(?,?,?)",
        &[revision, batch, &(at + 3_600_000).to_string()],
    )
}
pub(crate) fn finish(db: &impl Sql, batch: &str, revision: &str) -> Result<()> {
    let bound=db.documents("DELETE FROM object_uploads WHERE revision=? AND batch=? AND removing=0 AND EXISTS(SELECT 1 FROM import_files WHERE id=revision AND batch=object_uploads.batch) RETURNING revision AS doc",&[revision,batch])?;
    if bound.is_empty() {
        return Err(Error::Storage);
    }
    Ok(())
}
