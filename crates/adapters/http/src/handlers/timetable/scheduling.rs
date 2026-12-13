use crate::handlers::academics::curriculum;
use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::timetable::planning;
use edaya_school::domain::timetable::scheduling::{Materialize, Save};
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::{
    ports::timetable::Scheduling,
    services::{Session, timetable::scheduling as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    if let Some((name, _)) = path
        .strip_prefix("/core/entities/")
        .and_then(|p| p.split_once('/'))
    {
        return matches!(method, "POST" | "GET")
            && matches!(
                name,
                "schedules" | "teacher-unavailabilities" | "resources" | "resource-assignments"
            );
    }
    method == "POST"
        && matches!(
            path,
            "/core/commands/create-schedule"
                | "/core/commands/save-schedule"
                | "/core/commands/materialize-schedule"
                | "/core/queries/get-class-timetable-workspace"
                | "/core/queries/resolve-timetable-space"
                | "/core/commands/generate-class-group-timetable"
                | "/core/commands/generate-school-timetable"
        )
}

fn dates(v: &mut Value, at: Instant) -> Result<()> {
    v.as_object_mut()
        .ok_or(Error::Invalid("Missing entry"))?
        .entry("createdAt")
        .or_insert(json!(at));
    entities::dated(
        v,
        &[
            "createdAt",
            "specificDate",
            "startsAt",
            "endsAt",
            "effectiveFrom",
            "effectiveUntil",
            "updatedAt",
        ],
    )
}

pub(crate) fn handle(
    repo: &impl Scheduling,
    s: &Session,
    method: &str,
    path: &str,
    mut q: Value,
    at: Instant,
) -> Result<Value> {
    let a = &s.actor;
    if let Some((kind, key)) = path
        .strip_prefix("/core/entities/")
        .and_then(|v| v.split_once('/'))
    {
        if method == "GET" || matches!(key, "list" | "one" | "count") {
            let mut fields = vec!["id", "createdAt"];
            let rows = match kind {
                "schedules" => {
                    fields.extend([
                        "schoolId",
                        "classGroupId",
                        "scheduleKind",
                        "classSubjectId",
                        "title",
                        "isRecurring",
                        "dayOfWeek",
                        "startTime",
                        "endTime",
                        "specificDate",
                    ]);
                    serialization::rows(app::schedules(repo, a)?)?
                }
                "teacher-unavailabilities" => {
                    fields.extend([
                        "teacherId",
                        "academicYearId",
                        "recurrence",
                        "dayOfWeek",
                        "startTime",
                        "endTime",
                        "effectiveFrom",
                        "effectiveUntil",
                        "startsAt",
                        "endsAt",
                        "reason",
                        "isActive",
                        "updatedAt",
                    ]);
                    serialization::rows(app::absences(repo, a)?)?
                }
                "resources" => {
                    fields.extend([
                        "schoolId",
                        "name",
                        "shortName",
                        "description",
                        "kind",
                        "capacity",
                    ]);
                    serialization::rows(app::resources(repo, a)?)?
                }
                "resource-assignments" => {
                    fields.extend([
                        "resourceId",
                        "lessonSessionId",
                        "assessmentId",
                        "classGroupId",
                    ]);
                    serialization::rows(app::allocations(repo, a)?)?
                }
                _ => return Err(Error::Missing),
            };
            return filtering::resource(rows, method, key, q, &fields);
        }
        let save = |mut v: Value| {
            dates(&mut v, at)?;
            match kind {
                "schedules" => render(app::save(repo, a, body(v)?, false, at)?),
                "teacher-unavailabilities" => render(app::absence(repo, a, body(v)?)?),
                "resources" => {
                    entities::named(&mut v, false, at)?;
                    render(app::resource(repo, a, body(v)?)?)
                }
                "resource-assignments" => render(app::allocate(repo, a, body(v)?)?),
                _ => Err(Error::Missing),
            }
        };
        return match kind {
            "schedules" => entities::mutation("schedules", key, q, save, |id| {
                app::delete_schedule(repo, a, id)
            }),
            "teacher-unavailabilities" => {
                entities::mutation("teacherUnavailabilities", key, q, save, |id| {
                    app::delete_absence(repo, a, id)
                })
            }
            "resources" => entities::mutation("resources", key, q, save, |id| {
                app::delete_resource(repo, a, id)
            }),
            "resource-assignments" => {
                entities::mutation("resourceAssignments", key, q, save, |id| {
                    app::delete_allocation(repo, a, id)
                })
            }
            _ => Err(Error::Missing),
        };
    }
    match path {
        "/core/commands/create-schedule" => {
            dates(&mut q, at)?;
            render(app::save(repo, a, body(q)?, false, at)?)
        }
        "/core/commands/save-schedule" => {
            dates(&mut q["schedule"], at)?;
            let c: Save = body(q)?;
            render(app::save(
                repo,
                a,
                c.schedule,
                c.materialize.unwrap_or(true),
                at,
            )?)
        }
        "/core/commands/materialize-schedule" => render(app::materialize(
            repo,
            a,
            &body::<Materialize>(q)?.schedule_id,
            at,
        )?),
        "/core/queries/resolve-timetable-space" => render(app::space(repo, a, body(q)?)?),
        "/core/commands/generate-class-group-timetable"
        | "/core/commands/generate-school-timetable" => {
            for key in ["startDate", "endDate"] {
                if let Some(value) = q[key].as_str()
                    && let Ok(v) = value.parse::<Instant>()
                {
                    q[key] = json!(v.date_naive())
                }
            }
            let c: planning::Generate = body(q)?;
            let one = path.ends_with("class-group-timetable");
            if one != c.class_group_id.is_some() || one && c.class_group_ids.is_some() {
                return Err(Error::Invalid("Invalid timetable target"));
            }
            let mut result = app::generate(repo, a, c, at)?;
            if one {
                render(result.class_groups.pop().ok_or(Error::Storage)?)
            } else {
                render(result)
            }
        }
        "/core/queries/get-class-timetable-workspace" => {
            let ws = app::workspace(repo, s, body(q)?, at)?;
            let mut out = curriculum::teaching_workspace(ws.base);
            out["timetableEventsRaw"] = render(ws.events)?;
            out["lessonSessionsRaw"] = render(ws.lessons)?;
            out["resourceAssignmentsRaw"] = render(ws.allocations)?;
            out["resourcesRaw"] = render(ws.resources)?;
            out["schedulesRaw"] = render(ws.schedules)?;
            out["calendarEventsRaw"] = render(ws.calendar)?;
            out["homeworkAssessmentsRaw"] = render(ws.homework)?;
            Ok(out)
        }
        _ => Err(Error::Missing),
    }
}
