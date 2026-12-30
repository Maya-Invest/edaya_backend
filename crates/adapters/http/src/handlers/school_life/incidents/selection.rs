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

// A disjunction of string equalities on one field needs only one bound list.
// The existence guard keeps missing fields false even inside a $not.
fn alternatives(parts: &[Value], fields: Fields) -> Option<Condition> {
    let key = field(fields, parts.first()?.as_object()?.keys().next()?).ok()?;
    let mut values = Vec::with_capacity(parts.len());
    for part in parts {
        let item = part.as_object()?;
        if item.len() != 1 {
            return None;
        }
        let operand = item.get(key)?;
        let value = match operand {
            Value::Object(ops) if ops.len() == 1 => ops.get("$eq")?,
            _ => operand,
        };
        values.push(value.as_str()?.to_owned());
    }
    Some(All(vec![Exists(key), In(key, values)]))
}

fn filters(
    input: &Value,
    fields: Fields,
    nested: bool,
    invalid: &mut Vec<Condition>,
    remaining: &mut usize,
) -> Option<Condition> {
    let object = input.as_object()?;
    *remaining = remaining.checked_sub(1 + object.len())?;
    let mut terms = vec![];
    for (name, value) in object {
        match name.as_str() {
            "$offset" | "$limit" | "$orderBy" if !nested => {}
            "$not" => terms.push(Not(Box::new(filters(
                value, fields, true, invalid, remaining,
            )?))),
            "$and" | "$or" => {
                let parts = value.as_array()?;
                if name == "$or"
                    && let Some(term) = alternatives(parts, fields)
                {
                    terms.push(term);
                    continue;
                }
                let parts = parts
                    .iter()
                    .map(|v| filters(v, fields, true, invalid, remaining))
                    .collect::<Option<_>>()?;
                terms.push(if name == "$and" {
                    All(parts)
                } else {
                    Any(parts)
                });
            }
            _ => {
                let key = field(fields, name).ok()?;
                if let Some(ops) = value.as_object() {
                    *remaining = remaining.checked_sub(ops.len())?;
                }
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
    Some(All(terms))
}

fn documents(result: IncidentRows) -> Result<Vec<Value>> {
    match result {
        IncidentRows::Incidents(rows) => serialization::rows(rows),
        IncidentRows::Involvements(rows) => serialization::rows(rows),
        IncidentRows::Applied(rows) => serialization::rows(rows),
        IncidentRows::Count(_) => Err(Error::Storage),
    }
}

// Preserve the original row-dependent validation for filters that cannot be
// pushed down. SQLite still applies Grants and stable ordering before paging.
fn scan(
    scope: app::VisibleIncidents<'_, impl Incidents>,
    action: &str,
    input: &Value,
    fields: Fields,
    order: Vec<(&'static str, bool)>,
) -> Result<Value> {
    const BATCH: u32 = 128;
    // As in the catalog matcher, report operand errors before page errors.
    let bounds = filtering::bounds(input);
    let (skip, limit) = bounds.as_ref().copied().unwrap_or_default();
    let take = match action {
        "count" => 0,
        "one" => 1,
        _ => limit,
    };
    let mut offset = 0;
    let mut count = 0;
    let mut page = vec![];
    loop {
        let rows = documents(scope.read(Query {
            filter: All(vec![]),
            order: order.clone(),
            count: false,
            offset,
            limit: BATCH,
        })?)?;
        let last = rows.len() < BATCH as usize;
        for row in rows {
            // Even after the page fills, a later row can invalidate the query.
            if filtering::matches(&row, input, fields, false)? {
                if count >= skip && page.len() < take {
                    page.push(row);
                }
                count += 1;
            }
        }
        if last {
            break;
        }
        offset = offset.checked_add(BATCH).ok_or(Error::Storage)?;
    }
    if action == "count" {
        return Ok(json!({"count":count}));
    }
    bounds?;
    if action == "one" {
        page.pop().ok_or(Error::Missing)
    } else {
        Ok(Value::Array(page))
    }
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
    let mut order = vec![];
    for item in filtering::orders(&input, fields)? {
        let key = field(fields, &item.field)?;
        // Later comparisons of the same field can only compare equal.
        if !order.iter().any(|&(name, _)| name == key) {
            order.push((key, matches!(item.direction, Direction::Desc)));
        }
    }
    let mut invalid = vec![];
    // Bound SQL expansion by charging for each object, key and operator.
    // Values in a bound list add no SQL. Larger expressions use the matcher.
    let Some(filter) = filters(&input, fields, false, &mut invalid, &mut 48) else {
        return scan(scope, action, &input, fields, order);
    };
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
    if let IncidentRows::Count(count) = result {
        return Ok(json!({"count":count}));
    }
    let rows = documents(result)?;
    if action == "one" {
        rows.into_iter().next().ok_or(Error::Missing)
    } else {
        Ok(Value::Array(rows))
    }
}
