use edaya_school::domain::Result;

/// A transaction-scoped driver. Every query returns a single text column named doc.
pub trait Sql {
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()>;
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>>;
}

impl<D: Sql> Sql for &D {
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()> {
        (**self).execute(sql, args)
    }
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        (**self).documents(sql, args)
    }
}
