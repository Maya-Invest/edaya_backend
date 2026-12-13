use crate::domain::*;
use crate::domain::{
    academics::{
        academic::short_name,
        catalog::Grade,
        teaching::{ClassSubject, Subject, Workload},
    },
    enrollment::participation::{Participation, SelectionScope, Source},
    people::intake::nullable,
};
use std::collections::HashMap;
type IdMap = HashMap<String, String>;
type RevisionMap = HashMap<String, u32>;
fn text(v: &str) -> Result<String> {
    if v.trim().is_empty() {
        return Err(Error::Invalid("Missing name or identifier"));
    }
    Ok(v.trim().to_owned())
}
fn name(label: &str, new: Option<&str>, old: Option<&str>) -> Result<Option<String>> {
    short_name(label, new.or(old)).map(Some)
}

mod classes;
mod subjects;

pub use classes::{Category, CategoryInput, CreateClass, EditClass, LevelInput};
pub use subjects::{Offer, SubjectHours, SubjectInput};
