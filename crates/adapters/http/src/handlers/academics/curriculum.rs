use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::{Class, Error, Instant, Result};
use edaya_school::{
    ports::academics::Curriculum,
    services::{Session, academics::curriculum as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    if let Some((kind, action)) = path
        .strip_prefix("/core/entities/")
        .and_then(|s| s.split_once('/'))
    {
        return matches!(method, "GET" | "POST") && kind == "subject-categories"
            || method == "POST"
                && matches!(
                    (kind, action),
                    (
                        "grade-levels",
                        "save" | "batch-save" | "delete" | "batch-delete"
                    ) | ("class-subjects", "delete" | "batch-delete")
                );
    }
    method == "POST"
        && (path == "/core/queries/get-class-teaching-workspace"
            || matches!(
                path.strip_prefix("/core/commands/"),
                Some(
                    "configure-grade-level"
                        | "create-class-group"
                        | "update-class-group-configuration"
                        | "remove-class-group"
                        | "configure-subject-category"
                        | "configure-subject"
                        | "update-subject"
                        | "remove-subject"
                        | "set-class-subject-offered"
                        | "configure-class-subject-timetable"
                )
            ))
}

fn class(row: Class) -> Result<Value> {
    let mut v = render(row)?;
    let obj = v.as_object_mut().ok_or(Error::Storage)?;
    obj.remove("gradeOrder");
    obj.retain(|_, value| !value.is_null());
    Ok(v)
}

pub(crate) fn handle(
    repo: &impl Curriculum,
    s: &Session,
    method: &str,
    path: &str,
    mut input: Value,
    at: Instant,
) -> Result<Value> {
    let a = &s.actor;
    if path == "/core/queries/get-class-teaching-workspace" {
        let w = app::workspace(repo, s, &body(input["classGroupId"].clone())?)?;
        return Ok(teaching_workspace(w));
    }
    if let Some((name, key)) = path
        .strip_prefix("/core/entities/")
        .and_then(|v| v.split_once('/'))
    {
        let save = |mut v: Value| {
            entities::named(&mut v, false, at)?;
            entities::dated(&mut v, &["createdAt"])?;
            if name == "grade-levels" {
                render(app::save_level(repo, a, body(v)?)?)
            } else {
                render(app::category(repo, a, body(v)?, at)?)
            }
        };
        return match name {
            "subject-categories" if method == "GET" || matches!(key, "list" | "one" | "count") => {
                filtering::resource(
                    serialization::rows(app::categories(repo, a)?)?,
                    method,
                    key,
                    input,
                    &["id", "schoolId", "name", "shortName", "createdAt"],
                )
            }
            "subject-categories" => {
                entities::mutation("subjectCategories", key, input, save, |id| {
                    app::drop_category(repo, a, id)
                })
            }
            "grade-levels" => entities::mutation("gradeLevels", key, input, save, |id| {
                app::drop_grade(repo, a, id)
            }),
            "class-subjects" => entities::mutation(
                "classSubjects",
                key,
                input,
                |_| Err(Error::Missing),
                |id| app::reject_delete(repo, a, id),
            ),
            _ => Err(Error::Missing),
        };
    }
    entities::dated(&mut input, &["createdAt"])?;
    match path.strip_prefix("/core/commands/").ok_or(Error::Missing)? {
        "configure-grade-level" => {
            // The editor may round-trip a grade projection. Policy revisions
            // belong to the dedicated grading and report commands.
            if let Some(fields) = input.as_object_mut() {
                fields.remove("gradingPolicies");
                fields.remove("reportSettings");
            }
            render(app::level(repo, a, body(input)?, at)?)
        }
        "create-class-group" => class(app::create_class(repo, a, body(input)?, at)?),
        "update-class-group-configuration" => class(app::update_class(repo, a, body(input)?)?),
        "remove-class-group" => {
            let with_subjects = match input.get("withSubjects") {
                Some(v) => body(v.clone())?,
                None => false,
            };
            app::remove_class(
                repo,
                a,
                &body(input["classGroupId"].clone())?,
                with_subjects,
            )?;
            Ok(json!({"message":"remove-class-group completed"}))
        }
        "configure-subject-category" => render(app::category(repo, a, body(input)?, at)?),
        action @ ("update-subject" | "configure-subject") => {
            entities::check_school(&mut input, &a.profile().school_id)?;
            render(app::subject(
                repo,
                a,
                body(input)?,
                action == "update-subject",
                at,
            )?)
        }
        "remove-subject" => {
            app::remove_subject(repo, a, &body(input["subjectId"].clone())?)?;
            Ok(json!({"message":"remove-subject completed"}))
        }
        "set-class-subject-offered" => render(app::offer(repo, a, body(input)?, at)?),
        "configure-class-subject-timetable" => render(app::timetable(repo, a, body(input)?)?),
        _ => Err(Error::Missing),
    }
}

pub(crate) fn teaching_workspace(w: app::Workspace) -> Value {
    json!({"classSubjectsRaw":w.rows,"subjectsRaw":w.subjects,"subjectMattersRaw":w.matters,"categoryNameById":w.categories,"staffAssignmentsRaw":w.staff,"staffMembersRaw":w.members,"teacherAssignmentsRaw":w.assignments,"teachersRaw":w.teachers.iter().map(|v|json!({"id":v.id,"firstName":v.first_name,"lastName":v.last_name,"isActive":v.is_active})).collect::<Vec<_>>()})
}
