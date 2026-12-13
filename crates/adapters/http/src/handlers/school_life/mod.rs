pub(crate) mod attendance;
pub(crate) mod incidents;
pub(crate) mod logbook;
pub(crate) mod register;

use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::{
    ports::school_life::SchoolLife,
    services::{Session, school_life as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    matches!(method, "POST" | "GET")
        && (path.starts_with("/core/entities/calendar-events/")
            || path.starts_with("/core/entities/student-notes/")
            || path.starts_with("/core/entities/student-health-profiles/"))
        || method == "POST"
            && matches!(
                path,
                "/core/queries/get-student-notes-with-authors"
                    | "/core/commands/create-calendar-event"
                    | "/core/commands/create-student-note"
                    | "/core/commands/update-student-note"
                    | "/core/commands/upsert-student-health-profile"
            )
}

pub(crate) fn handle(
    repo: &impl SchoolLife,
    s: &Session,
    method: &str,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &s.actor;
    let save = |mut row: Value| -> Result<Value> {
        let object = row
            .as_object_mut()
            .ok_or(Error::Invalid("Invalid calendar event"))?;
        object.entry("createdAt").or_insert(json!(now));
        entities::dated(&mut row, &["startDate", "endDate", "createdAt"])?;
        render(app::save_event(repo, actor, body(row)?)?)
    };
    if let Some(key) = path.strip_prefix("/core/entities/calendar-events/") {
        if method == "POST" && matches!(key, "save" | "delete" | "batch-save" | "batch-delete") {
            if key == "batch-save"
                && let Some(items) = input["entities"].as_array()
            {
                let mut ids = std::collections::HashSet::new();
                for item in items {
                    let id = item["id"]
                        .as_str()
                        .ok_or(Error::Invalid("Missing event ID"))?;
                    if !ids.insert(id.trim()) {
                        return Err(Error::Forbidden);
                    }
                }
            }
            return entities::mutation("calendarEvents", key, input, save, |id| {
                app::delete_event(repo, actor, id)
            });
        }
        // The pinned repository omits these optional fields on subsequent reads.
        // Keep the values in storage so a later contract can expose them.
        let mut events = app::calendar(repo, actor)?;
        for row in &mut events {
            row.start_time = None;
            row.end_time = None;
            row.location = None;
        }
        return filtering::resource(
            serialization::rows(events)?,
            method,
            key,
            input,
            &[
                "id",
                "schoolId",
                "academicYearId",
                "scopeKind",
                "scopeId",
                "title",
                "kind",
                "startDate",
                "endDate",
                "isNonSchoolDay",
                "location",
                "createdAt",
            ],
        );
    }
    if let Some(key) = path.strip_prefix("/core/entities/student-notes/") {
        return filtering::resource(
            serialization::rows(app::notes(repo, actor, None)?)?,
            method,
            key,
            input,
            &[
                "id",
                "schoolId",
                "studentId",
                "authorStaffId",
                "title",
                "category",
                "visibility",
                "createdAt",
                "updatedAt",
            ],
        );
    }
    if let Some(key) = path.strip_prefix("/core/entities/student-health-profiles/") {
        return filtering::resource(
            serialization::rows(app::health(repo, actor)?)?,
            method,
            key,
            input,
            &[
                "id",
                "schoolId",
                "studentId",
                "bloodType",
                "createdAt",
                "updatedAt",
            ],
        );
    }
    entities::dated(&mut input, &["createdAt", "updatedAt"])?;
    match path {
        "/core/commands/create-calendar-event" => save(input),
        "/core/commands/create-student-note" => {
            render(app::create(repo, actor, body(input)?, now)?)
        }
        "/core/commands/update-student-note" => render(app::edit(repo, actor, body(input)?, now)?),
        "/core/commands/upsert-student-health-profile" => {
            render(app::upsert(repo, actor, body(input)?, now)?)
        }
        "/core/queries/get-student-notes-with-authors" => {
            let (notes, staff) = app::with_authors(repo, actor, body(input)?)?;
            let authors = staff
                .into_iter()
                .map(|v| json!({"id":v.id,"name":format!("{} {}",v.first_name,v.last_name)}))
                .collect::<Vec<_>>();
            Ok(json!({"notes":notes,"authors":authors}))
        }
        _ => Err(Error::Missing),
    }
}
