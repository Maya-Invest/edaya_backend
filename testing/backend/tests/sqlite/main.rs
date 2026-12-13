//! SQLite integration tests shared by the native and Worker storage implementations.
use edaya_http::{SchoolRequest, dispatch};
use edaya_school::domain::*;
use edaya_sqlite::{InitialSchool, SCHEMA, Store};
use edaya_sqlite_native::Native;
use rusqlite::Connection;
use serde_json::{Value, json};

use helpers::*;

mod administration;
mod attendance_rules;
mod billing;
mod communications;
mod deliveries;
mod documents;
mod families;
#[cfg(any(feature = "local-fixtures", feature = "staging-seed"))]
mod fixtures;
mod helpers;
mod imports;
mod marks;
mod membership;
mod notifications;
mod operators;
mod outbox;
mod permissions;
mod replication;
mod reports;
mod school_directory;
mod student_transfers;
mod subject_choices;
mod surveys;
mod teacher_workflows;
mod timetable;
