//! Compile production SQL against the actual schemas, including foreign key
//! checks and optional predicates. Set EDAYA_SQL_PLAN_REPORT to a local file
//! to inspect every distinct statement and its EXPLAIN QUERY PLAN output.
#[path = "sql_plans/generated.rs"]
mod generated;
#[path = "sql_plans/inventory.rs"]
mod inventory;
#[path = "sql_plans/projections.rs"]
mod projections;
#[path = "sql_plans/review.rs"]
mod review;
#[path = "sql_plans/templates.rs"]
mod templates;
use edaya_sqlite::{SCHEMA, identity, platform};
use rusqlite::Connection;
use std::{cell::RefCell, collections::BTreeMap, io::Write};

struct Plans {
    db: Connection,
    statements: RefCell<BTreeMap<String, String>>,
}

impl Plans {
    fn new(schema: &str) -> Self {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        db.execute_batch(schema).unwrap();
        Self {
            db,
            statements: RefCell::default(),
        }
    }
    fn add(&self, origin: &str, sql: &str) {
        self.statements
            .borrow_mut()
            .insert(sql.trim().to_owned(), origin.to_owned());
    }
    fn check(self, name: &str, schema: &str, report: &mut dyn Write) {
        self.db.execute_batch(schema).unwrap();
        let mut errors = Vec::new();
        let statements = self.statements.into_inner();
        for (sql, path) in &statements {
            let mut stmt = match self.db.prepare(&format!("EXPLAIN QUERY PLAN {sql}")) {
                Ok(s) => s,
                Err(e) => {
                    errors.push(format!("{path} {sql}: {e}"));
                    continue;
                }
            };
            let mut rows = stmt.raw_query();
            let mut plan = vec![];
            while let Some(row) = rows.next().unwrap() {
                let detail: String = row.get(3).unwrap();
                plan.push(detail);
            }
            let text = sql.split_whitespace().collect::<Vec<_>>().join(" ");
            for step in &plan {
                if !review::reviewed(path, &text, step) {
                    errors.push(format!("{path} {step} in {:.135}", text));
                }
            }
            writeln!(report, "{name}\t{path}\t{text}\t{}", plan.join(";")).unwrap();
        }
        eprintln!("{name}: {} statements", statements.len());
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }
}

#[test]
fn production_queries_use_reviewed_plans() {
    let source = inventory::Inventory::read();
    let school = Plans::new(SCHEMA);
    let platform = Plans::new(platform::SCHEMA);
    let identity = Plans::new(identity::SCHEMA);
    use edaya_sqlite::partition::Owner;
    school.db.execute_batch(Owner::School.schema()).unwrap();
    platform
        .db
        .execute_batch(Owner::DeliveryLimiter.schema())
        .unwrap();
    identity.db.execute_batch(Owner::Account.schema()).unwrap();
    templates::collect(&source, &school, &platform, &identity);
    projections::collect(&school).unwrap();
    generated::run(&school, &platform).unwrap();
    let mut report: Box<dyn Write> = match std::env::var_os("EDAYA_SQL_PLAN_REPORT") {
        Some(path) => Box::new(std::io::BufWriter::new(
            std::fs::File::create(path).unwrap(),
        )),
        None => Box::new(std::io::sink()),
    };
    school.check("school", SCHEMA, &mut report);
    platform.check("platform", platform::SCHEMA, &mut report);
    identity.check("identity", identity::SCHEMA, &mut report);
}
