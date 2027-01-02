//! SQLite integration tests shared by the native and Worker storage implementations.
use edaya_foundation::Database;
use edaya_foundation::FixtureSql;
use edaya_http::{SchoolRequest, dispatch};
use edaya_school::domain::*;
use edaya_sqlite::{InitialSchool, SCHEMA, Store};
use serde_json::{Value, json};

use helpers::*;

mod academic_year;
mod administration;
mod attendance_rules;
mod billing;
mod communications;
mod deliveries;
mod documents;
mod families;
#[cfg(all(
    not(target_arch = "wasm32"),
    any(feature = "local-fixtures", feature = "staging-seed")
))]
mod fixtures;
mod helpers;
mod imports;
mod marks;
mod membership;
mod notifications;
mod operators;
mod outbox;
mod permissions;
mod ranking;
mod reconciliation;
mod replication;
mod reports;
mod school_directory;
mod student_transfers;
mod subject_choices;
mod surveys;
mod teacher_workflows;
mod timetable;
