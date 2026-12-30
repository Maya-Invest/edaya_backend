//! Full School requests, including store opening and access checks.
use super::{Cost, Meter};
use edaya_foundation::{Database, FixtureSql};
use edaya_http::{SchoolRequest, dispatch};
use edaya_school::domain::*;
use edaya_sqlite::{InitialSchool, SCHEMA, Store};
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "../../sqlite/helpers.rs"]
mod helpers;
use helpers::*;

mod billing;
mod campaign;
mod evaluation;
mod incident;
mod payment;
mod ranking;
mod reconciliation;

fn measure(db: &Database, request: SchoolRequest, target: &'static str) -> (Result<Value>, Cost) {
    let cost = Cost {
        target: Some(target),
        ..Cost::default()
    };
    let result = edaya_foundation::atomic(db, |tx| {
        let store = Store::open(Meter(tx, &cost), &request.school)?;
        dispatch(&store, request, "2026-09-01T08:30:00Z".parse().unwrap())
    });
    (result, cost)
}

struct Budget {
    calls: usize,
    targeted: usize,
    rows: usize,
    steps: i32,
}

impl Cost {
    fn check_bytes(&self, label: &str, size: u32, limit: usize) {
        let bytes = self.bytes.get();
        eprintln!("{label}-bytes,{size},{bytes}");
        assert!(bytes <= limit, "{label} at {size}: {bytes} bytes > {limit}");
    }

    fn check(&self, label: &str, size: u32, limit: Budget) {
        let (calls, targeted, rows, steps) = (
            self.reads.get(),
            self.targeted.get(),
            self.rows.get(),
            self.steps.get(),
        );
        eprintln!(
            "{label},{size},{calls},{targeted},{rows},{steps},{}",
            self.target_rows.get()
        );
        assert!(
            rows <= limit.rows,
            "{label} at {size}: {rows} rows > {}",
            limit.rows
        );
        assert!(
            calls <= limit.calls,
            "{label} at {size}: {calls} calls > {}",
            limit.calls
        );
        assert_eq!(
            targeted, limit.targeted,
            "{label} at {size}: targeted calls"
        );
        assert!(
            steps <= limit.steps,
            "{label} at {size}: {steps} steps > {}",
            limit.steps
        );
    }
}
