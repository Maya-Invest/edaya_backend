//! Collect the actual SELECTs assembled from the schema catalog, including
//! the predicates for years and for individual conversations.
use super::Plans;
use edaya_school::domain::Result;
use edaya_sqlite::{
    Sql,
    partition::{Key, Partition},
};
use edaya_sqlite_native::Native;

struct Snapshot<'a>(&'a Plans);

impl Sql for Snapshot<'_> {
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()> {
        Native(&self.0.db).execute(sql, args)
    }

    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        self.0.add("snapshot", sql);
        Native(&self.0.db).documents(sql, args)
    }
}

pub(super) fn collect(school: &Plans) -> Result<()> {
    let db = Snapshot(school);
    db.execute("SAVEPOINT snapshot_plans", &[])?;
    db.execute("INSERT INTO years(doc) VALUES(?)", &[r#"{"id":"y1"}"#])?;
    let key = Key::School("s".into());
    let source = Partition::open(&db, &key)?;
    for target in [
        Key::SchoolYear("s".into(), "y1".into()),
        Key::SchoolFinance("s".into()),
        Key::SchoolNotifications("s".into()),
        Key::SchoolAnalytics("s".into()),
        Key::Conversation("s".into(), "c".into()),
    ] {
        source.school_snapshot(&target, true)?;
    }
    db.execute("ROLLBACK TO snapshot_plans", &[])?;
    db.execute("RELEASE snapshot_plans", &[])
}
