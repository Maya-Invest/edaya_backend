//! Filtering for bounded, tenant-local reference catalogs after authorization.
//! High-volume resources apply scope and pagination in storage.
use crate::request::body;
use edaya_school::domain::{Error, Result};
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::{Value, json};
use std::cmp::Ordering;

pub(crate) const BAD: Error = Error::Invalid("Invalid entity query");

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Direction {
    Asc,
    Desc,
}

#[derive(Deserialize)]
pub(crate) struct Order {
    pub(crate) field: String,
    pub(crate) direction: Direction,
}

fn condition(key: &str, field: &str, query: &Value) -> Result<bool> {
    if let Some(s) = query.as_str() {
        return Ok(field == s);
    }
    let ops = query.as_object().ok_or(BAD)?;
    let mut pass = true;
    for (op, value) in ops {
        let text = || value.as_str().ok_or(BAD);
        pass &= match op.as_str() {
            "$eq" => field == text()?,
            "$ne" => field != text()?,
            // The inbox searches the authorized message text literally. In
            // particular, percent signs and underscores are ordinary text.
            "$contains" if matches!(key, "title" | "body") => {
                let needle = text()?;
                if needle.chars().count() > 200 {
                    return Err(BAD);
                }
                field.to_lowercase().contains(&needle.to_lowercase())
            }
            "$exists" => value.as_bool().ok_or(BAD)?,
            "$lt" => field < text()?,
            "$gt" => field > text()?,
            "$gte" => field >= text()?,
            "$lte" => field <= text()?,
            "$in" | "$nin" => {
                let mut found = false;
                for item in value.as_array().ok_or(BAD)? {
                    found |= item.as_str().ok_or(BAD)? == field;
                }
                found == (op == "$in")
            }
            _ => return Err(BAD),
        };
    }
    Ok(pass)
}

pub(crate) fn matches(row: &Value, input: &Value, fields: &[&str], nested: bool) -> Result<bool> {
    let mut pass = true;
    for (key, query) in input.as_object().ok_or(BAD)? {
        pass &= match key.as_str() {
            "$orderBy" | "$offset" | "$limit" if !nested => true,
            "$not" => !matches(row, query, fields, true)?,
            "$and" | "$or" => {
                let is_and = key == "$and";
                let mut result = is_and;
                for term in query.as_array().ok_or(BAD)? {
                    let yes = matches(row, term, fields, true)?;
                    if is_and { result &= yes } else { result |= yes }
                }
                result
            }
            field if fields.contains(&field) => match &row[field] {
                Value::String(s) => condition(field, s, query)?,
                Value::Bool(v) => match query {
                    Value::Bool(b) => v == b,
                    Value::Object(o) if o.len() == 1 && o.contains_key("$eq") => {
                        *v == o["$eq"].as_bool().ok_or(BAD)?
                    }
                    _ => return Err(BAD),
                },
                Value::Null => query.is_null() || query.get("$exists") == Some(&Value::Bool(false)),
                _ => return Err(BAD),
            },
            _ => return Err(BAD),
        };
    }
    Ok(pass)
}

pub(crate) fn orders(input: &Value, fields: &[&str]) -> Result<Vec<Order>> {
    let orders: Vec<Order> = input
        .get("$orderBy")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or_default();
    if orders.iter().any(|o| !fields.contains(&o.field.as_str())) {
        return Err(BAD);
    }
    Ok(orders)
}

pub(crate) fn bounds(input: &Value) -> Result<(usize, usize)> {
    let offset: usize = input
        .get("$offset")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(0);
    let limit: usize = input
        .get("$limit")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(50);
    if limit == 0 {
        return Err(BAD);
    }
    Ok((offset, limit.min(500)))
}

fn list(
    rows: Vec<Value>,
    action: &str,
    input: Value,
    fields: &[&str],
    integer_order_fields: &[&str],
) -> Result<Value> {
    let orders = orders(&input, fields)?;
    let mut results = vec![];
    for item in rows {
        if matches(&item, &input, fields, false)? {
            results.push(item)
        }
    }
    if action == "count" {
        return Ok(json!({"count":results.len()}));
    }
    if !orders.is_empty() {
        results.sort_by(|a, b| {
            for order in &orders {
                let (left, right) = (&a[&order.field], &b[&order.field]);
                let cmp = if integer_order_fields.contains(&order.field.as_str()) {
                    left.as_i64().cmp(&right.as_i64())
                } else {
                    left.as_str().cmp(&right.as_str())
                };
                if cmp != Ordering::Equal {
                    return match order.direction {
                        Direction::Asc => cmp,
                        Direction::Desc => cmp.reverse(),
                    };
                }
            }
            Ordering::Equal
        })
    }
    let (offset, limit) = bounds(&input)?;
    let mut page = results.into_iter().skip(offset).take(limit);
    match action {
        "one" => page.next().ok_or(Error::Missing),
        "list" => Ok(Value::Array(page.collect())),
        _ => Err(Error::Missing),
    }
}

pub(crate) fn resource_id(action: &str) -> Result<std::borrow::Cow<'_, str>> {
    if action.is_empty() || action.contains('/') {
        return Err(Error::Missing);
    }
    percent_decode_str(action).decode_utf8().map_err(|_| BAD)
}

pub(crate) fn resource(
    rows: Vec<Value>,
    method: &str,
    action: &str,
    input: Value,
    fields: &[&str],
) -> Result<Value> {
    resource_with_integer_order(rows, method, action, input, fields, &[])
}

pub(crate) fn resource_with_integer_order(
    rows: Vec<Value>,
    method: &str,
    action: &str,
    input: Value,
    fields: &[&str],
    integer_order_fields: &[&str],
) -> Result<Value> {
    match method {
        "GET" => {
            let id = resource_id(action)?;
            rows.into_iter()
                .find(|row| row["id"] == id.as_ref())
                .ok_or(Error::Missing)
        }
        "POST" if matches!(action, "list" | "one" | "count") => {
            list(rows, action, input, fields, integer_order_fields)
        }
        _ => Err(Error::Missing),
    }
}
