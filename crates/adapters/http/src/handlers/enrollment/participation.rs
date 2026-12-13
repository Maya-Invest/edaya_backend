use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use crate::shared::serialization::names;
use edaya_school::domain::{Error, Instant, OfferingId, Result, StudentId, YearId};
use edaya_school::{
    ports::enrollment::Selections,
    services::{Session, enrollment::participation as app},
};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    method == "POST"
        && matches!(
            path,
            "/core/commands/manage-student-subject-enrollments"
                | "/core/queries/get-student-subject-enrollments"
                | "/core/queries/get-class-subject-roster"
        )
        || path.starts_with("/core/entities/subject-enrollments/")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StudentQuery {
    student_id: StudentId,
    academic_year_id: Option<YearId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RosterQuery {
    class_subject_id: OfferingId,
    at: Instant,
}

pub(crate) fn handle(
    repo: &impl Selections,
    session: &Session,
    method: &str,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    match path {
        "/core/commands/manage-student-subject-enrollments" => {
            render(app::manage(repo, &session.actor, body(input)?, now)?)
        }
        "/core/queries/get-student-subject-enrollments" => {
            let q: StudentQuery = body(input)?;
            let data = app::student(repo, session, &q.student_id, q.academic_year_id.as_ref())?;
            let mut offerings = vec![];
            for (row, name, optional) in data.offerings {
                let mut item = render(row)?;
                item["name"] = json!(name);
                item["isOptional"] = json!(optional);
                offerings.push(item);
            }
            Ok(
                json!({"studentId":q.student_id,"enrollments":data.enrollments,"periods":data.periods,"offerings":offerings,"placements":data.placements}),
            )
        }
        "/core/queries/get-class-subject-roster" => {
            entities::dated(&mut input, &["at"])?;
            let q: RosterQuery = body(input)?;
            let data = app::roster(repo, session, &q.class_subject_id, q.at, now)?;
            Ok(
                json!({"classSubjectId":q.class_subject_id,"at":q.at.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"periods":data.periods,"revision":data.revision,"basis":if data.available{"current_selection"}else{"unavailable"},"count":data.available.then_some(data.students.len()),"students":names(&data.students),"enrollments":data.enrollments}),
            )
        }
        _ => {
            let action = path
                .strip_prefix("/core/entities/subject-enrollments/")
                .ok_or(Error::Missing)?;
            filtering::resource(
                serialization::rows(app::rows(repo, session)?)?,
                method,
                action,
                input,
                &[
                    "id",
                    "studentClassEnrollmentId",
                    "classSubjectId",
                    "scope",
                    "source",
                    "enrolledAt",
                    "endedAt",
                    "deletedAt",
                    "deletedBy",
                    "revision",
                    "createdAt",
                ],
            )
        }
    }
}
