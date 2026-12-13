use crate::handlers::corrections;
use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::school_life::incidents::{Incident, Proposal};
use edaya_school::domain::{ClassId, Error, Instant, LessonId, Result};
use edaya_school::{
    ports::{corrections::Corrections, school_life::Incidents},
    services::{Session, school_life::incidents as app},
};
use ring::digest::{SHA256, digest};
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    match method {
        "GET"
            if matches!(
                path,
                "/core/teacher/incidents"
                    | "/core/teacher/incidents/detail"
                    | "/core/staff/incidents/lesson-options"
            ) =>
        {
            true
        }
        "POST"
            if matches!(
                path,
                "/core/commands/record-incident"
                    | "/core/commands/update-incident"
                    | "/core/commands/resolve-incident"
                    | "/core/commands/resolve-incident-with-outcomes"
                    | "/core/commands/add-student-involvement"
                    | "/core/commands/configure-disciplinary-action"
                    | "/core/commands/apply-disciplinary-action"
                    | "/core/commands/update-student-disciplinary-action-status"
                    | "/core/commands/edit-teacher-incident"
                    | "/core/commands/take-over-teacher-incident"
                    | "/core/commands/append-incident-follow-up"
                    | "/core/commands/remove-incident"
                    | "/core/commands/remove-disciplinary-action"
                    | "/core/queries/get-incident-sanctions"
            ) =>
        {
            true
        }
        _ => [
            "incidents",
            "disciplinary-actions",
            "student-incident-involvements",
            "student-disciplinary-actions",
        ]
        .iter()
        .any(|name| path.starts_with(&format!("/core/entities/{name}/"))),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Query {
    class_group_id: ClassId,
    incident_id: Option<String>,
    selected_id: Option<LessonId>,
    cursor: Option<String>,
    q: Option<String>,
}

const BAD: Error = Error::Invalid("Invalid incident cursor");
struct Cursor {
    signature: String,
    after: Option<String>,
}

impl Cursor {
    fn new(session: &Session, q: &Query, lesson: bool) -> Result<Self> {
        let p = session.actor.profile();
        let grants = p
            .grants
            .iter()
            .filter(|g| {
                if lesson {
                    matches!(
                        g.permission.as_str(),
                        "TIMETABLE_READ"
                            | "ATTENDANCE_RECORD"
                            | "CLASS_LOGBOOK_MANAGE"
                            | "DISCIPLINE_CREATE"
                    )
                } else {
                    matches!(
                        g.permission.as_str(),
                        "DISCIPLINE_CREATE" | "DISCIPLINE_READ"
                    )
                }
            })
            .collect::<Vec<_>>();
        let identity = json!([
            p.subject_id,
            p.actor_id,
            p.school_id,
            session.actor.year(),
            q.class_group_id,
            lesson,
            grants,
            q.q.as_deref().unwrap_or("")
        ]);
        let signature = digest(&SHA256, identity.to_string().as_bytes())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let after = if let Some(token) = &q.cursor {
            if token.len() > 4096 {
                return Err(BAD);
            }
            let [sig, id]: [String; 2] = serde_json::from_str(token).map_err(|_| BAD)?;
            if sig != signature || id.is_empty() {
                return Err(BAD);
            }
            Some(id)
        } else {
            None
        };
        Ok(Self { signature, after })
    }
    fn encode(&self, id: &str) -> String {
        json!([self.signature, id]).to_string()
    }
}

fn item(row: &Incident, locked: bool, precision: chrono::SecondsFormat) -> Value {
    json!({"id":row.id,"title":row.title,"description":row.description,"date":row.date.to_rfc3339_opts(precision,true),"kind":row.kind,"status":row.status,"locked":locked})
}

fn page(repo: &impl Incidents, session: &Session, q: Query) -> Result<Value> {
    let cursor = Cursor::new(session, &q, false)?;
    let before = if let Some(raw) = &cursor.after {
        let (date, id): (Instant, String) = serde_json::from_str(raw).map_err(|_| BAD)?;
        if id.is_empty() {
            return Err(BAD);
        }
        Some((date, id))
    } else {
        None
    };
    let rows = app::page(repo, &session.actor, &q.class_group_id, before)?;
    let items = rows
        .iter()
        .take(30)
        .map(|(row, locked)| item(row, *locked, chrono::SecondsFormat::Micros))
        .collect::<Vec<_>>();
    let next = if rows.len() > items.len() {
        let last = items.last().ok_or(Error::Storage)?;
        Some(cursor.encode(&json!([last["date"], last["id"]]).to_string()))
    } else {
        None
    };
    Ok(json!({"items":items,"nextCursor":next}))
}

fn detail(repo: &impl Corrections, session: &Session, q: Query) -> Result<Value> {
    let row = app::detail(
        repo,
        &session.actor,
        &q.class_group_id,
        q.incident_id.as_deref().ok_or(BAD)?,
    )?;
    let proposal = Proposal {
        workflow: "discipline".into(),
        target_id: row.id.clone(),
        title: row.title.clone(),
        description: Some(row.description.clone()),
        kind: row.kind,
        student_ids: vec![],
    };
    let eligibility = corrections::official(
        repo,
        session,
        edaya_school::domain::corrections::Proposal::Incident(proposal),
    )?;
    let locked = eligibility["locked"].as_bool().ok_or(Error::Storage)?;
    Ok(
        json!({"incident":item(&row,locked,chrono::SecondsFormat::Millis),"eligibility":eligibility}),
    )
}

fn options(repo: &impl Incidents, session: &Session, q: Query) -> Result<Value> {
    let cursor = Cursor::new(session, &q, true)?;
    let search = q.q.unwrap_or_default().trim().to_lowercase();
    let mut selected = None;
    let mut items = vec![];
    for row in app::lessons(repo, session, &q.class_group_id)? {
        let starts = row
            .starts_at
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let option = json!({"id":row.id,"startsAt":starts,"displayLabel":row.display_label});
        if q.selected_id.as_ref() == Some(&row.id) {
            selected = Some(option.clone())
        }
        if items.len() <= 30
            && cursor
                .after
                .as_ref()
                .is_none_or(|after| row.id.as_str() > after.as_str())
            && format!("{} · {starts}", row.display_label)
                .to_lowercase()
                .contains(&search)
        {
            items.push(option)
        }
    }
    let next = if items.len() > 30 {
        items.truncate(30);
        Some(cursor.encode(items[29]["id"].as_str().ok_or(Error::Storage)?))
    } else {
        None
    };
    Ok(json!({"items":items,"selected":selected,"nextCursor":next}))
}

fn entities(
    repo: &impl Incidents,
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
) -> Result<Value> {
    let actor = &session.actor;
    let (name, action) = path
        .strip_prefix("/core/entities/")
        .and_then(|p| p.split_once('/'))
        .ok_or(Error::Missing)?;
    let (rows, fields): (Vec<Value>, &[&str]) = match name {
        "incidents" => (
            serialization::rows(app::incidents(repo, actor)?)?,
            &[
                "id",
                "schoolId",
                "title",
                "description",
                "date",
                "kind",
                "reporterId",
                "classGroupId",
                "lessonSessionId",
                "status",
                "resolutionNotes",
                "resolvedAt",
                "resolvedByStaffId",
                "createdAt",
                "updatedAt",
            ],
        ),
        "disciplinary-actions" => (
            serialization::rows(app::catalog(repo, actor)?)?,
            &[
                "id",
                "schoolId",
                "name",
                "shortName",
                "kind",
                "severity",
                "defaultDurationDays",
                "description",
                "createdAt",
            ],
        ),
        "student-incident-involvements" => (
            serialization::rows(app::links(repo, actor)?)?,
            &[
                "id",
                "incidentId",
                "studentId",
                "role",
                "notes",
                "createdAt",
            ],
        ),
        "student-disciplinary-actions" => (
            serialization::rows(app::actions(repo, actor, None)?)?,
            &[
                "id",
                "schoolId",
                "incidentId",
                "studentId",
                "disciplinaryActionId",
                "assignedByStaffId",
                "startsAt",
                "endsAt",
                "status",
                "notes",
                "createdAt",
                "updatedAt",
            ],
        ),
        _ => return Err(Error::Missing),
    };
    filtering::resource(rows, method, action, input, fields)
}

pub(crate) fn handle(
    repo: &impl Corrections,
    session: &Session,
    method: &str,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    if path.starts_with("/core/entities/") {
        return entities(repo, session, method, path, input);
    }
    if path.starts_with("/core/commands/") {
        entities::dated(
            &mut input,
            &["date", "startsAt", "endsAt", "createdAt", "updatedAt"],
        )?;
        for key in ["involvedStudents", "sanctions"] {
            if let Some(rows) = input.get_mut(key).and_then(Value::as_array_mut) {
                for row in rows {
                    entities::dated(row, &["startsAt", "endsAt", "createdAt"])?
                }
            }
        }
    }
    let id = |name: &str| {
        input[name]
            .as_str()
            .ok_or(Error::Invalid("Missing identifier"))
    };
    match path {
        "/core/teacher/incidents" => page(repo, session, body(input)?),
        "/core/teacher/incidents/detail" => detail(repo, session, body(input)?),
        "/core/staff/incidents/lesson-options" => options(repo, session, body(input)?),
        "/core/commands/record-incident" => render(app::record(repo, actor, body(input)?, now)?),
        "/core/commands/update-incident" => render(app::update(repo, actor, body(input)?, now)?),
        "/core/commands/resolve-incident" => render(app::resolve(repo, actor, body(input)?, now)?),
        "/core/commands/resolve-incident-with-outcomes" => {
            render(app::outcomes(repo, actor, body(input)?, now)?)
        }
        "/core/commands/add-student-involvement" => {
            render(app::add(repo, actor, body(input)?, now)?)
        }
        "/core/commands/configure-disciplinary-action" => {
            render(app::configure(repo, actor, body(input)?, now)?)
        }
        "/core/commands/apply-disciplinary-action" => {
            render(app::assign(repo, actor, body(input)?, now)?)
        }
        "/core/commands/update-student-disciplinary-action-status" => {
            render(app::status(repo, actor, body(input)?, now)?)
        }
        "/core/commands/edit-teacher-incident" => {
            render(app::edit(repo, actor, body(input)?, now)?)
        }
        "/core/commands/take-over-teacher-incident" => {
            render(app::take_over(repo, actor, body(input)?, now)?)
        }
        "/core/commands/append-incident-follow-up" => {
            render(app::follow(repo, actor, body(input)?, now)?)
        }
        "/core/commands/remove-incident" => {
            app::remove(repo, actor, id("incidentId")?)?;
            Ok(json!({"message":"remove-incident completed"}))
        }
        "/core/commands/remove-disciplinary-action" => {
            app::delete_action(repo, actor, id("disciplinaryActionId")?)?;
            Ok(json!({"message":"remove-disciplinary-action completed"}))
        }
        "/core/queries/get-incident-sanctions" => {
            let sanctions = app::actions(repo, actor, Some(id("incidentId")?))?;
            let actions = if sanctions.is_empty() {
                vec![]
            } else {
                app::catalog(repo, actor)?
                    .into_iter()
                    .filter(|a| sanctions.iter().any(|s| s.disciplinary_action_id == a.id))
                    .map(|a| json!({"id":a.id,"name":a.name}))
                    .collect()
            };
            Ok(json!({"sanctions":sanctions,"actions":actions}))
        }
        _ => Err(Error::Missing),
    }
}
