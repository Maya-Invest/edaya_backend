//! Translate the entity endpoint's string and missing-field rules to scoped records.
use super::*;
use crate::shared::filtering::{BAD, Direction};
use edaya_school::ports::{
    read_models::{
        Comparison::*,
        Condition::{self, *},
        Query,
    },
    school_life::IncidentRows,
};

type Fields = &'static [&'static str];

fn field(fields: Fields, name: &str) -> Result<&'static str> {
    fields.iter().copied().find(|f| *f == name).ok_or(BAD)
}

fn condition(key: &'static str, value: &Value) -> Result<Condition> {
    if let Some(text) = value.as_str() {
        return Ok(Compare(key, Equal, text.to_owned()));
    }
    let mut terms = vec![];
    for (op, v) in value.as_object().ok_or(BAD)? {
        match op.as_str() {
            "$exists" => {
                v.as_bool().ok_or(BAD)?;
            }
            "$contains" if key == "title" => {
                let needle = v.as_str().ok_or(BAD)?;
                if needle.chars().count() > 200 {
                    return Err(BAD);
                }
                terms.push(Contains(key, needle.to_owned()));
            }
            "$in" | "$nin" => {
                let items = serde_json::from_value(v.clone()).map_err(|_| BAD)?;
                let term = In(key, items);
                terms.push(if op == "$nin" {
                    Not(Box::new(term))
                } else {
                    term
                });
            }
            _ => {
                let cmp = match op.as_str() {
                    "$eq" => Equal,
                    "$ne" => NotEqual,
                    "$gt" => Greater,
                    "$lt" => Less,
                    "$gte" => AtLeast,
                    "$lte" => AtMost,
                    _ => return Err(BAD),
                };
                terms.push(Compare(key, cmp, v.as_str().ok_or(BAD)?.to_owned()));
            }
        }
    }
    Ok(All(terms))
}

fn filters(
    input: &Value,
    fields: Fields,
    nested: bool,
    invalid: &mut Vec<Condition>,
) -> Result<Condition> {
    let mut terms = vec![];
    for (name, value) in input.as_object().ok_or(BAD)? {
        match name.as_str() {
            "$offset" | "$limit" | "$orderBy" if !nested => {}
            "$not" => terms.push(Not(Box::new(filters(value, fields, true, invalid)?))),
            "$and" | "$or" => {
                let parts = value
                    .as_array()
                    .ok_or(BAD)?
                    .iter()
                    .map(|v| filters(v, fields, true, invalid))
                    .collect::<Result<_>>()?;
                terms.push(if name == "$and" {
                    All(parts)
                } else {
                    Any(parts)
                });
            }
            _ => {
                let key = field(fields, name)?;
                let term = condition(key, value).unwrap_or_else(|_| {
                    // The existing matcher checks a string operand only on
                    // rows where this field exists. Missing values accept a
                    // bare null or $exists:false, including in nested filters.
                    invalid.push(Exists(key));
                    All(vec![])
                });
                if value.is_null() || value.get("$exists") == Some(&Value::Bool(false)) {
                    terms.push(Not(Box::new(Exists(key))));
                } else {
                    // Force a missing optional key to false, even under
                    // negation. SQL comparison alone would produce NULL.
                    terms.push(All(vec![Exists(key), term]));
                }
            }
        }
    }
    Ok(All(terms))
}

pub(super) fn read(
    scope: app::VisibleIncidents<'_, impl Incidents>,
    method: &str,
    action: &str,
    input: Value,
    fields: Fields,
) -> Result<Value> {
    let (action, input) = match (method, action) {
        ("GET", id) => ("one", json!({"id":filtering::resource_id(id)?})),
        ("POST", "list" | "one" | "count") => (action, input),
        _ => return Err(Error::Missing),
    };
    let order = filtering::orders(&input, fields)?
        .into_iter()
        .map(|o| {
            Ok((
                field(fields, &o.field)?,
                matches!(o.direction, Direction::Desc),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut invalid = vec![];
    let filter = filters(&input, fields, false, &mut invalid).unwrap_or_else(|_| {
        invalid.push(All(vec![]));
        All(vec![])
    });
    if !invalid.is_empty()
        && !matches!(
            scope.read(Query {
                filter: Any(invalid),
                order: vec![],
                count: true,
                limit: 1,
                offset: 0
            })?,
            IncidentRows::Count(0)
        )
    {
        return Err(BAD);
    }
    let count = action == "count";
    let (offset, limit) = if count {
        (0, 1)
    } else {
        filtering::bounds(&input)?
    };
    let result = scope.read(Query {
        filter,
        order,
        count,
        limit: if action == "one" { 1 } else { limit as u32 },
        offset: offset.min(u32::MAX as usize) as u32,
    })?;
    let rows = match result {
        IncidentRows::Incidents(rows) => render(rows)?,
        IncidentRows::Involvements(rows) => render(rows)?,
        IncidentRows::Applied(rows) => render(rows)?,
        IncidentRows::Count(count) => return Ok(json!({"count":count})),
    };
    if action == "one" {
        rows.get(0).cloned().ok_or(Error::Missing)
    } else {
        Ok(rows)
    }
}
