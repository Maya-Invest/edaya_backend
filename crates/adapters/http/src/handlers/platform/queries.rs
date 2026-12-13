use crate::request::body;
use edaya_platform::domain::{DirectoryQuery, OrganizationFilter, OrganizationQuery};
use edaya_platform::domain::{Error, Result, SchoolId};
use serde_json::Value;

fn bounded(value: &Value) -> Result<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
        .map(String::from)
        .ok_or(Error::Invalid("Invalid identifier"))
}

fn page(input: &Value, extra: &[&str]) -> Result<(u32, u32, Option<String>)> {
    let invalid = Error::Invalid("Invalid directory query");
    let rows = input.as_object().ok_or(invalid.clone())?;
    if rows.keys().any(|k| {
        !matches!(k.as_str(), "offset" | "limit" | "search") && !extra.contains(&k.as_str())
    }) {
        return Err(invalid);
    }
    let limit = input
        .get("limit")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(25);
    let offset = input
        .get("offset")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(0);
    let search = input
        .get("search")
        .map(|v| {
            v.as_str()
                .map(|s| s.trim().to_owned())
                .ok_or(invalid.clone())
        })
        .transpose()?;
    if !(1..=100).contains(&limit)
        || search
            .as_ref()
            .is_some_and(|s| s.encode_utf16().count() > 200)
    {
        return Err(invalid);
    }
    Ok((limit, offset, search))
}

pub(super) fn directory(input: Value, lookup: bool) -> Result<DirectoryQuery> {
    let (limit, offset, search) = page(
        &input,
        if lookup {
            &["id"]
        } else {
            &["active", "organizationId"]
        },
    )?;
    let organization = match input.get("organizationId") {
        None => OrganizationFilter::Any,
        Some(Value::Null) => OrganizationFilter::Unassigned,
        Some(value) => OrganizationFilter::Assigned(bounded(value)?),
    };
    let active = input.get("active").cloned().map(body).transpose()?;
    let id = input
        .get("id")
        .map(|v| SchoolId::new(&bounded(v)?))
        .transpose()?;
    Ok(DirectoryQuery {
        limit,
        offset,
        search,
        organization,
        active,
        id,
    })
}

pub(super) fn organizations(input: Value) -> Result<OrganizationQuery> {
    let (limit, offset, search) = page(&input, &["ids"])?;
    let ids = input
        .get("ids")
        .map(|v| {
            v.as_array()
                .filter(|items| (1..=100).contains(&items.len()))
                .ok_or(Error::Invalid("Invalid organization IDs"))?
                .iter()
                .map(bounded)
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?;
    Ok(OrganizationQuery {
        limit,
        offset,
        search,
        ids,
    })
}
