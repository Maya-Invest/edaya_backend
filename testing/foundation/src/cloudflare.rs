//! Miniflare adapter for synchronous fixture setup, probes and transactions.
//! Application repositories delegate to the same Driver as the Worker.
use edaya_school::domain;
use edaya_sqlite::Sql;
use edaya_sqlite_do::Driver;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use wasm_bindgen::{JsCast, JsValue, closure::ScopedClosure};
use worker::{
    SqlStorageValue as Param, State, js_sys::Function, worker_sys::types::DurableObjectState,
};

thread_local! {
    static CONTEXT: RefCell<Option<(Function,Function)>> = const { RefCell::new(None) };
}

pub fn run(open: JsValue, transaction: Function, check: impl FnOnce()) -> String {
    console_error_panic_hook::set_once();
    CONTEXT.set(Some((open.unchecked_into(), transaction)));
    let result = crate::run(check);
    CONTEXT.take();
    result
}

pub struct Database {
    driver: Driver,
    active: Cell<bool>,
}

pub struct FixtureSql<'a>(pub &'a Database);
impl Sql for FixtureSql<'_> {
    fn documents(&self, sql: &str, args: &[&str]) -> domain::Result<Vec<String>> {
        self.0.driver.documents(sql, args)
    }
    fn execute(&self, sql: &str, args: &[&str]) -> domain::Result<()> {
        self.0.driver.execute(sql, args)
    }
}

pub fn transact<T>(db: &Database, f: impl FnOnce(&Database) -> (T, bool)) -> T {
    let txn = CONTEXT.with_borrow(|ctx| ctx.as_ref().unwrap().1.clone());
    assert!(!db.active.replace(true), "nested transaction");
    let mut op = Some(f);
    let mut result = None;
    {
        let mut callback = || {
            let (value, commit) = op.take().unwrap()(db);
            result = Some(value);
            commit
        };
        let cb = ScopedClosure::<dyn FnMut() -> bool>::borrow_mut_aborting(&mut callback);
        txn.call1(&JsValue::NULL, cb.as_ref())
            .expect("transactionSync");
    }
    db.active.set(false);
    result.expect("transaction did not execute")
}

pub fn transaction<T>(
    db: &mut Database,
    f: impl FnOnce(FixtureSql) -> domain::Result<T>,
) -> domain::Result<T> {
    crate::atomic(db, |tx| f(FixtureSql(tx)))
}

#[macro_export]
macro_rules! params {
    ($($v:expr),+ $(,)?) => { serde_json::json!([$($v),+]) };
}

pub trait Args {
    fn values(self) -> Vec<Param>;
}
impl Args for Value {
    fn values(self) -> Vec<Param> {
        self.as_array()
            .unwrap()
            .iter()
            .map(|arg| match arg {
                Value::Null => Param::Null,
                Value::String(s) => Param::String(s.clone()),
                Value::Number(n) => n
                    .as_i64()
                    .map(Param::Integer)
                    .unwrap_or_else(|| Param::Float(n.as_f64().unwrap())),
                _ => panic!("unsupported binding {arg}"),
            })
            .collect()
    }
}

impl Args for [(); 0] {
    fn values(self) -> Vec<Param> {
        vec![]
    }
}
macro_rules! bindings {
    ($($n:literal),+) => {$(
        impl<T: Serialize> Args for [T;$n] {
            fn values(self) -> Vec<Param> {json!(self).values()}
        }
    )+};
}
bindings!(1, 2, 3, 4, 5, 6, 7, 8);

pub struct Row(Vec<Param>);
impl Row {
    pub fn get<I: TryInto<usize>, T: DeserializeOwned>(&self, index: I) -> Result<T, String> {
        let i = index.try_into().map_err(|_| "invalid index")?;
        let value = match &self.0[i] {
            Param::Null => Value::Null,
            Param::String(s) => json!(s),
            Param::Integer(n) => json!(n),
            Param::Float(n) if n.fract() == 0.0 => json!(*n as i64),
            Param::Float(n) => json!(n),
            Param::Boolean(b) => json!(b),
            Param::Blob(bytes) => json!(bytes),
        };
        serde_json::from_value(value).map_err(|err| err.to_string())
    }
}
impl Database {
    pub fn open_in_memory() -> Result<Self, JsValue> {
        let state = CONTEXT.with_borrow(|ctx| ctx.as_ref().unwrap().0.call0(&JsValue::NULL))?;
        let state = State::from(state.unchecked_into::<DurableObjectState>());
        Ok(Self {
            driver: Driver(state.storage().sql()),
            active: Cell::new(false),
        })
    }

    pub fn is_autocommit(&self) -> bool {
        !self.active.get()
    }

    pub fn execute_batch(&self, sql: &str) -> worker::Result<()> {
        if sql.trim_end_matches(';') == "PRAGMA foreign_keys=OFF" {
            self.driver.0.exec("PRAGMA defer_foreign_keys=ON", None)?;
            return Ok(());
        }
        if sql.trim_end_matches(';') == "PRAGMA foreign_keys=ON" {
            self.driver.0.exec("PRAGMA defer_foreign_keys=OFF", None)?;
            return Ok(());
        }
        if sql.trim().is_empty() {
            return Ok(());
        }
        self.driver
            .0
            .exec(&sql.replace("CREATE TEMP TRIGGER", "CREATE TRIGGER"), None)?;
        Ok(())
    }

    pub fn execute(&self, sql: &str, args: impl Args) -> worker::Result<usize> {
        self.driver.0.exec(sql, args.values())?;
        self.query_row("SELECT changes()", [], |row| row.get(0))
            .map_err(worker::Error::RustError)
    }

    pub fn query_row<T, A: Args, F: FnOnce(&Row) -> Result<T, String>>(
        &self,
        sql: &str,
        args: A,
        read: F,
    ) -> Result<T, String> {
        let cursor = self
            .driver
            .0
            .exec(sql, args.values())
            .map_err(|e| e.to_string())?;
        let row = cursor
            .raw()
            .next()
            .ok_or("missing row")?
            .map_err(|e| e.to_string())?;
        read(&Row(row))
    }
}

pub fn columns(db: &Database, table: &str) -> Vec<String> {
    let cursor = db
        .driver
        .0
        .exec(&format!("PRAGMA table_info({table})"), None)
        .unwrap();
    cursor
        .raw()
        .map(|r| Row(r.unwrap()).get(1).unwrap())
        .collect()
}

pub fn execute_values(db: &Database, sql: &str, args: Vec<&Value>) -> usize {
    db.execute(sql, json!(args)).unwrap()
}
