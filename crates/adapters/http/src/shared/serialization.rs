use crate::response::render;
use edaya_school::domain::{Class, Error, Result, Student};
use serde::Serialize;
use serde_json::{Value, json};

pub(crate) fn rows<T: Serialize>(items: Vec<T>) -> Result<Vec<Value>> {
    items.into_iter().map(render).collect()
}

pub(crate) fn classes(items: Vec<Class>) -> Result<Vec<Value>> {
    let mut items = rows(items)?;
    for item in &mut items {
        item.as_object_mut()
            .ok_or(Error::Storage)?
            .remove("gradeOrder");
    }
    Ok(items)
}

pub(crate) fn names(rows: &[Student]) -> Vec<Value> {
    rows.iter()
        .map(|s| json!({"id":s.id,"firstName":s.first_name,"lastName":s.last_name}))
        .collect()
}
