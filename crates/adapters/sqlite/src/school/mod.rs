//! Per-school tables and repositories. Each group implements its school ports.
mod bootstrap;
mod receipts;
mod search;
mod store;

mod academics;
mod access;
mod assessments;
mod communications;
mod corrections;
mod documents;
mod enrollment;
mod feedback;
mod finance;
mod imports;
mod notifications;
mod onboarding;
mod people;
mod platform;
mod read_models;
mod reporting;
mod school_life;
mod timetable;

pub use bootstrap::InitialSchool;
pub use platform::projection;
pub const SCHEMA: &str = include_str!(concat!(env!("OUT_DIR"), "/native_school.sql"));
pub use store::Store;
