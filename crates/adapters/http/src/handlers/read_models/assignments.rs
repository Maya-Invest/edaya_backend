use crate::{request::body, response::render};
use edaya_school::{
    domain::{Error, Result, YearId},
    ports::{academics::TeachingReads, read_models::StaffCatalog},
    services::{Session, academics::teaching},
};
use serde::Deserialize;
use serde_json::{Value, json};

// Subject assignments store only the offering. Include its owning class on
// the wire without turning it into a homeroom grant in the stored record.
pub(in crate::handlers) fn render_assignments(
    repo: &impl TeachingReads,
    items: Vec<edaya_school::domain::academics::teaching::Assignment>,
) -> Result<Vec<Value>> {
    teaching::assignment_classes(repo, items)?
        .into_iter()
        .map(|(assignment, class)| {
            let mut row = render(assignment)?;
            if let Some(id) = class {
                row["classGroupId"] = json!(id);
            }
            Ok(row)
        })
        .collect()
}

pub(super) fn catalog(
    repo: &(impl StaffCatalog + TeachingReads),
    session: &Session,
    input: Value,
) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Request {
        academic_year_id: YearId,
    }
    let q: Request = body(input)?;
    let catalog = teaching::catalog(repo, session, &q.academic_year_id)?;
    let mut assignments = render(catalog.assignments)?;
    for row in assignments.as_array_mut().ok_or(Error::Storage)? {
        row.as_object_mut().ok_or(Error::Storage)?.retain(|k, _| {
            matches!(
                k.as_str(),
                "id" | "status"
                    | "kind"
                    | "startsAt"
                    | "endsAt"
                    | "classGroupId"
                    | "classSubjectId"
            )
        });
    }
    let classes = catalog
        .classes
        .iter()
        .map(|c| {
            json!({
                "id": c.id, "name": c.name, "attendanceMode": c.attendance_mode
            })
        })
        .collect::<Vec<_>>();
    let offerings = catalog
        .program
        .offerings
        .iter()
        .map(|c| {
            json!({
                "id": c.id, "subjectId": c.subject_id, "classGroupId": c.class_group_id
            })
        })
        .collect::<Vec<_>>();
    let subjects = catalog
        .program
        .subjects
        .iter()
        .map(|s| json!({"id": s.id, "name": s.name}))
        .collect::<Vec<_>>();
    Ok(json!({
        "assignments": assignments,
        "classes": classes,
        "classSubjects": offerings,
        "subjects": subjects,
    }))
}
