use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::people::intake::LabelKind;
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::{
    ports::people::Intake,
    services::{Session, people::intake as app},
};
use serde_json::{Value, json};

fn label(name: &str) -> Option<(LabelKind, &'static str)> {
    match name {
        "academic-disciplines" | "configure-academic-discipline" => {
            Some((LabelKind::Discipline, "academicDisciplines"))
        }
        "placement-statuses" | "configure-placement-status" => {
            Some((LabelKind::Placement, "placementStatuses"))
        }
        "staff-roles" | "configure-staff-role" => Some((LabelKind::Role, "staffRoles")),
        _ => None,
    }
}

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    if let Some(p) = path.strip_prefix("/core/entities/")
        && matches!(method, "GET" | "POST")
        && let Some((name, _)) = p.split_once('/')
    {
        return matches!(
            name,
            "student-academic-year-profiles"
                | "teacher-academic-year-profiles"
                | "academic-disciplines"
                | "placement-statuses"
                | "staff-roles"
        );
    }
    method == "POST"
        && matches!(
            path.strip_prefix("/core/commands/"),
            Some(
                "update-school-configuration"
                    | "correct-human-identifier"
                    | "configure-academic-discipline"
                    | "configure-placement-status"
                    | "configure-staff-role"
                    | "upsert-student-academic-year-profile"
                    | "upsert-teacher-academic-year-profile"
                    | "remove-student-academic-year-profile"
                    | "remove-teacher-academic-year-profile"
            )
        )
}

pub(crate) fn handle(
    repo: &impl Intake,
    s: &Session,
    method: &str,
    path: &str,
    mut input: Value,
    at: Instant,
) -> Result<Value> {
    let a = &s.actor;
    if let Some((name, key)) = path
        .strip_prefix("/core/entities/")
        .and_then(|v| v.split_once('/'))
    {
        let (rows, fields): (Vec<Value>, &[&str]) = match name {
            "student-academic-year-profiles" => (
                serialization::rows(app::students(repo, a)?)?,
                &[
                    "id",
                    "schoolId",
                    "studentId",
                    "academicYearId",
                    "placementStatusId",
                    "isRepeating",
                    "createdAt",
                    "updatedAt",
                ],
            ),
            "teacher-academic-year-profiles" => (
                serialization::rows(app::teachers(repo, a)?)?,
                &[
                    "id",
                    "schoolId",
                    "teacherId",
                    "academicYearId",
                    "declaredHours",
                    "hoursPeriod",
                    "hoursPeriodLabel",
                    "createdAt",
                    "updatedAt",
                ],
            ),
            _ => {
                let (k, name) = label(name).ok_or(Error::Missing)?;
                if method == "POST" && matches!(key, "delete" | "batch-delete") {
                    return entities::mutation(
                        name,
                        key,
                        input,
                        |_| Err(Error::Missing),
                        |id| app::remove_label(repo, a, k, id),
                    );
                }
                (
                    serialization::rows(app::labels(repo, a, k)?)?,
                    &[
                        "id",
                        "schoolId",
                        "name",
                        "shortName",
                        "isActive",
                        "createdAt",
                        "updatedAt",
                    ],
                )
            }
        };
        return filtering::resource(rows, method, key, input, fields);
    }
    let command = path.strip_prefix("/core/commands/").ok_or(Error::Missing)?;
    if label(command).is_some() {
        entities::check_school(&mut input, &a.profile().school_id)?;
    }
    match command {
        "update-school-configuration" => render(app::update(repo, a, body(input)?)?),
        "correct-human-identifier" => render(app::correct(repo, a, body(input)?, at)?),
        "upsert-student-academic-year-profile" => render(app::student(repo, a, body(input)?, at)?),
        "upsert-teacher-academic-year-profile" => render(app::teacher(repo, a, body(input)?, at)?),
        "remove-student-academic-year-profile" | "remove-teacher-academic-year-profile" => {
            let id = input["id"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or(Error::Invalid("Missing profile identifier"))?;
            app::remove(
                repo,
                a,
                command == "remove-teacher-academic-year-profile",
                id,
                at,
            )?;
            Ok(json!({"id":id}))
        }
        _ => render(app::configure(
            repo,
            a,
            label(command).ok_or(Error::Missing)?.0,
            body(input)?,
            at,
        )?),
    }
}
