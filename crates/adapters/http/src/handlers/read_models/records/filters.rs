use super::{Action, INVALID, fields::field};
use crate::request::body;
use edaya_school::{
    domain::Result,
    ports::read_models::{Collection, Comparison, Condition, Query},
};
use serde_json::Value;

fn negate(item: Condition, negate: bool) -> Condition {
    if negate {
        Condition::Not(Box::new(item))
    } else {
        item
    }
}

fn comparison(field: &'static str, key: &str, v: &Value) -> Result<Condition> {
    use Comparison::*;
    if key == "$exists" {
        return Ok(negate(
            Condition::Exists(field),
            !v.as_bool().ok_or(INVALID)?,
        ));
    }
    if matches!(key, "$in" | "$nin") {
        let list: Vec<String> = body(v.clone())?;
        return Ok(negate(Condition::In(field, list), key == "$nin"));
    }
    if v.is_null() && matches!(key, "$eq" | "$ne") {
        return Ok(negate(Condition::Exists(field), key == "$eq"));
    }
    if matches!(
        field,
        "hasAccess"
            | "isPrimary"
            | "isBillingContact"
            | "legalGuardian"
            | "canPickup"
            | "receivesAcademicReports"
            | "receivesAttendanceAlerts"
    ) {
        if !matches!(key, "$eq" | "$ne") {
            return Err(INVALID);
        }
        return Ok(negate(
            Condition::Flag(field, v.as_bool().ok_or(INVALID)?),
            key == "$ne",
        ));
    }
    let op = match key {
        "$eq" => Equal,
        "$ne" => NotEqual,
        "$lt" => Less,
        "$gt" => Greater,
        "$lte" => AtMost,
        "$gte" => AtLeast,
        _ => return Err(INVALID),
    };
    Ok(Condition::Compare(
        field,
        op,
        v.as_str().ok_or(INVALID)?.to_owned(),
    ))
}

fn filters(input: &Value, c: Collection, depth: usize, budget: &mut usize) -> Result<Condition> {
    if depth > 12 {
        return Err(INVALID);
    }
    *budget = budget.checked_sub(1).ok_or(INVALID)?;
    let mut terms = vec![];
    for (k, v) in input.as_object().ok_or(INVALID)? {
        match k.as_str() {
            "$offset" | "$limit" | "$orderBy" if depth == 0 => {}
            "$and" | "$or" => {
                let nested = v
                    .as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .map(|part| filters(part, c, depth + 1, budget))
                    .collect::<Result<_>>()?;
                terms.push(if k == "$and" {
                    Condition::All(nested)
                } else {
                    Condition::Any(nested)
                })
            }
            "$not" => terms.push(negate(filters(v, c, depth + 1, budget)?, true)),
            key => {
                let f = field(key, c)?;
                if let Some(ops) = v.as_object() {
                    for (key, operand) in ops {
                        terms.push(comparison(f, key, operand)?);
                    }
                } else {
                    terms.push(comparison(f, "$eq", v)?)
                }
            }
        }
    }
    *budget = budget.checked_sub(terms.len()).ok_or(INVALID)?;
    Ok(Condition::All(terms))
}

pub(super) fn query(input: &Value, c: Collection, action: Action) -> Result<Query> {
    let mut order = vec![];
    if let Some(orders) = input.get("$orderBy") {
        for item in orders.as_array().ok_or(INVALID)? {
            let desc = match item["direction"].as_str() {
                Some("asc") => false,
                Some("desc") => true,
                _ => return Err(INVALID),
            };
            order.push((field(item["field"].as_str().ok_or(INVALID)?, c)?, desc));
        }
    }
    let limit: u32 = input
        .get("$limit")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(50);
    if limit == 0 || order.len() > 16 {
        return Err(INVALID);
    }
    Ok(Query {
        filter: filters(input, c, 0, &mut 240)?,
        order,
        limit: if action == Action::One {
            1
        } else {
            limit.min(500)
        },
        offset: input
            .get("$offset")
            .cloned()
            .map(body)
            .transpose()?
            .unwrap_or(0),
        count: action == Action::Count,
    })
}
