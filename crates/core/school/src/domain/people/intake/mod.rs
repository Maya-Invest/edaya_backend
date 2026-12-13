use crate::domain::academics::academic::short_name;
use crate::domain::*;
use std::collections::HashSet;
pub(in crate::domain) fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
fn text(value: String) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Error::Invalid("A value is required"));
    }
    Ok(value.into())
}

mod annual;
mod labels;

pub use annual::{
    Correct, Corrected, EditStudentAnnual, EditTeacherAnnual, StudentAnnual, TeacherAnnual,
};
pub use labels::{Configuration, Configure, Group, Label, LabelKind, default_roles};
