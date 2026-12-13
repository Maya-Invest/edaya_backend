use crate::{
    request::body,
    shared::{filtering, serialization},
};
use edaya_school::{
    domain::{Error, Result, StudentId},
    ports::documents::Files,
    services::{Session, documents::files as app},
};
use percent_encoding::percent_decode_str;
use serde_json::Value;

pub(super) fn attachments(
    repo: &impl Files,
    s: &Session,
    method: &str,
    action: &str,
    input: Value,
) -> Result<Value> {
    let ids = if method == "GET" {
        vec![
            percent_decode_str(action)
                .decode_utf8()
                .map_err(|_| Error::Missing)?
                .into_owned(),
        ]
    } else if let Some(id) = input["id"].as_str() {
        vec![id.to_owned()]
    } else if input["id"]["$in"].is_array() {
        body(input["id"]["$in"].clone())?
    } else {
        vec![]
    };
    // Empty filters mean all attachments to the repository. An explicit
    // empty membership test instead matches no files.
    let rows = if input["id"]["$in"].as_array().is_some_and(Vec::is_empty) && method != "GET" {
        Vec::new()
    } else {
        serialization::rows(app::list(repo, s, &ids)?)?
    };
    filtering::resource(
        rows,
        method,
        action,
        input,
        &[
            "id",
            "schoolId",
            "ownerKind",
            "ownerId",
            "purpose",
            "fileName",
            "mimeType",
            "status",
            "createdAt",
            "uploadedById",
            "sizeBytes",
        ],
    )
}
pub(super) fn photos(
    repo: &impl Files,
    s: &Session,
    method: &str,
    action: &str,
    input: Value,
) -> Result<Value> {
    let student = input["studentId"]
        .as_str()
        .map(StudentId::new)
        .transpose()?;
    filtering::resource(
        serialization::rows(app::visible(repo, s, student.as_ref())?)?,
        method,
        action,
        input,
        &[
            "id",
            "schoolId",
            "studentId",
            "status",
            "submitterGuardianId",
            "attachmentId",
            "version",
            "createdAt",
            "updatedAt",
            "reviewedAt",
            "reviewerStaffId",
        ],
    )
}
