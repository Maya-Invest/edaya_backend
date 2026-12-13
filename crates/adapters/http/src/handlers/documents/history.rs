use crate::shared::{
    filtering::{self, BAD},
    serialization::rows,
};
use edaya_school::{
    domain::{ClassId, Error, Result, StudentId, YearId, documents::Query},
    ports::documents::Documents,
    services::{Session, documents as app},
};
use percent_encoding::percent_decode_str;
use serde_json::Value;

const FIELDS: &[&str] = &[
    "id",
    "templateKey",
    "templateVersion",
    "locale",
    "academicYearId",
    "sourceType",
    "sourceId",
    "studentId",
    "classGroupId",
    "number",
    "status",
    "createdAt",
];

// Only flat equality predicates can safely narrow the repository query.
// The whole filter (including ordering and pagination) still runs on the
// authorized projection, never on private render packets or storage keys.
fn selection(input: &Value) -> Query {
    Query {
        student_id: input["studentId"]
            .as_str()
            .and_then(|id| StudentId::new(id).ok()),
        academic_year_id: input["academicYearId"]
            .as_str()
            .and_then(|id| YearId::new(id).ok()),
        class_group_id: input["classGroupId"]
            .as_str()
            .and_then(|id| ClassId::new(id).ok()),
        template_key: input["templateKey"].as_str().map(str::to_owned),
        source_id: input["sourceId"].as_str().map(str::to_owned),
        status: input["status"].as_str().map(str::to_owned),
    }
}

pub(super) fn entity(
    repo: &impl Documents,
    s: &Session,
    method: &str,
    action: &str,
    input: Value,
) -> Result<Value> {
    if action.is_empty() || action.contains('/') {
        return Err(Error::Missing);
    }
    if method == "GET" {
        let id = percent_decode_str(action).decode_utf8().map_err(|_| BAD)?;
        return crate::response::render(app::get(repo, s, &id).map_err(|e| match e {
            Error::Forbidden => Error::Missing,
            other => other,
        })?);
    }
    let items = app::list(repo, s, selection(&input))?;
    filtering::resource(rows(items)?, method, action, input, FIELDS)
}
