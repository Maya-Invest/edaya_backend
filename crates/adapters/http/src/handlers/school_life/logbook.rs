use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::serialization;
use edaya_school::domain::school_life::logbook::{Child, PageQuery};
use edaya_school::domain::{Error, Instant, LessonId, OfferingId, Result};
use edaya_school::{
    ports::school_life::Logbook,
    services::{Session, school_life::logbook as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    (method == "GET" && path == "/core/teacher/logbook")
        || (method == "POST"
            && matches!(
                path,
                "/core/commands/configure-subject-matter"
                    | "/core/commands/remove-subject-matter"
                    | "/core/commands/save-teacher-logbook"
                    | "/core/commands/validate-teacher-logbook"
                    | "/core/queries/get-guardian-curriculum"
                    | "/core/queries/get-class-logbook"
                    | "/core/queries/get-class-subject-labels"
            ))
        || path.starts_with("/core/entities/subject-matters/")
        || path.starts_with("/core/entities/class-subject-matters/")
        || path.starts_with("/core/entities/class-subject-progress/")
}

fn page(repo: &impl Logbook, session: &Session, q: PageQuery) -> Result<Value> {
    let actor = &session.actor;
    let p = actor.profile();
    let year = actor.year().ok_or(Error::Forbidden)?;
    let invalid = Error::Invalid("Invalid teacher logbook cursor");
    let mut fields = vec![
        p.school_id.to_string(),
        p.actor_id.to_string(),
        year.to_string(),
        q.class_group_id.to_string(),
        q.class_subject_id.to_string(),
        q.view.clone(),
    ];
    let before = if let Some(cursor) = &q.cursor {
        if cursor.len() > 4096 {
            return Err(invalid);
        }
        let raw: [String; 8] = serde_json::from_str(cursor).map_err(|_| invalid.clone())?;
        if raw[..6] != fields || !raw[6].ends_with('Z') {
            return Err(invalid);
        }
        Some((
            raw[6].parse::<Instant>().map_err(|_| invalid.clone())?,
            LessonId::try_from(raw[7].clone()).map_err(|_| invalid)?,
        ))
    } else {
        None
    };
    let mut rows = app::page(repo, session, &q, before)?;
    let next = if rows.len() > 30 {
        rows.truncate(30);
        let item = render(rows.last().ok_or(Error::Storage)?)?;
        fields.push(item["startsAt"].as_str().ok_or(Error::Storage)?.into());
        fields.push(item["id"].as_str().ok_or(Error::Storage)?.into());
        Some(serde_json::to_string(&fields).map_err(|_| Error::Storage)?)
    } else {
        None
    };
    Ok(json!({"items":rows,"nextCursor":next}))
}

fn family(rows: app::Curriculum) -> Value {
    let matters = rows
        .matters
        .iter()
        .map(|m| json!({"id":m.id,"name":m.name,"sequenceOrder":m.sequence_order}))
        .collect::<Vec<_>>();
    let sessions=rows.lessons.iter().map(|l|{
        let mut item=json!({"id":l.id,"classGroupId":l.class_group_id,"classSubjectId":l.class_subject_id,"displayLabel":l.display_label,"startsAt":l.starts_at.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"endsAt":l.ends_at.to_rfc3339_opts(chrono::SecondsFormat::Millis,true)});
        if let Some(note)=&l.session_note{item["sessionNote"]=json!(note)}
        item
    }).collect::<Vec<_>>();
    let progress=rows.entries.iter().map(|e|{
        let mut item=json!({"classSubjectMatterId":e.class_subject_matter_id,"lessonSessionId":e.lesson_session_id,"completed":e.completed});
        if let Some(note)=&e.notes{item["notes"]=json!(note)}
        item
    }).collect::<Vec<_>>();
    json!({"links":rows.links,"matters":matters,"sessions":sessions,"progress":progress})
}

fn instructors(i: app::Instructors) -> Value {
    let teachers=i.teachers.iter().map(|t|json!({"id":t.id,"firstName":t.first_name,"lastName":t.last_name,"isActive":t.is_active})).collect::<Vec<_>>();
    json!({"staffAssignmentsRaw":i.staff_assignments,"teacherAssignmentsRaw":i.teacher_assignments,"teachersRaw":teachers,"staffMembersRaw":i.staff})
}

fn book(b: app::Book) -> Result<Value> {
    let mut out = instructors(b.instructors);
    out["classSubjectsRaw"] = render(b.program.offerings)?;
    out["subjectsRaw"] = render(b.program.subjects)?;
    out["lessonSessionsRaw"] = render(b.curriculum.lessons)?;
    out["classSubjectProgressRaw"] = render(b.curriculum.entries)?;
    out["classSubjectMattersRaw"] = render(b.curriculum.links)?;
    out["subjectMattersRaw"] = render(b.curriculum.matters)?;
    Ok(out)
}

pub(crate) fn handle(
    repo: &impl Logbook,
    session: &Session,
    method: &str,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    match path {
        "/core/teacher/logbook" => page(repo, session, body(input)?),
        "/core/commands/configure-subject-matter" => {
            entities::dated(&mut input, &["createdAt"])?;
            render(app::configure(repo, actor, body(input)?, now)?)
        }
        "/core/commands/remove-subject-matter" => {
            let id = input["subjectMatterId"]
                .as_str()
                .ok_or(Error::Invalid("Missing chapter"))?;
            app::remove(repo, actor, id)?;
            Ok(json!({"message":"remove-subject-matter completed"}))
        }
        "/core/commands/save-teacher-logbook" => render(app::save(repo, actor, body(input)?, now)?),
        "/core/commands/validate-teacher-logbook" => {
            render(app::validate(repo, actor, body(input)?, now)?)
        }

        "/core/queries/get-class-logbook" => book(app::book(repo, session, body(input)?)?),
        "/core/queries/get-guardian-curriculum" => Ok(family(app::guardian(
            repo,
            actor,
            body::<Child>(input)?,
            now,
        )?)),
        "/core/queries/get-class-subject-labels" => {
            let ids: Vec<OfferingId> = body(input["classSubjectIds"].clone())?;
            if !(1..=100).contains(&ids.len()) {
                return Err(Error::Invalid("Invalid subject IDs"));
            }
            let program = app::subject_labels(repo, session, &ids)?;
            Ok(
                json!({"items":program.into_iter().map(|(id,class,name)|json!({"id":id,"classId":class,"name":name})).collect::<Vec<_>>()}),
            )
        }
        _ => {
            let (resource, action) = path
                .strip_prefix("/core/entities/")
                .and_then(|p| p.split_once('/'))
                .ok_or(Error::Missing)?;
            let (rows, fields): (Vec<Value>, &[&str]) = match resource {
                "subject-matters" => (
                    serialization::rows(app::chapters(repo, session)?)?,
                    &[
                        "id",
                        "subjectId",
                        "name",
                        "shortName",
                        "description",
                        "sequenceOrder",
                        "progressWeight",
                        "estimatedHours",
                        "createdAt",
                    ],
                ),
                "class-subject-matters"
                    if method == "POST" && matches!(action, "delete" | "batch-delete") =>
                {
                    return entities::mutation(
                        "classSubjectMatters",
                        action,
                        input,
                        |_| Err(Error::Missing),
                        |id| app::remove_link(repo, actor, id),
                    );
                }
                "class-subject-matters" => (
                    serialization::rows(app::links(repo, session)?)?,
                    &[
                        "id",
                        "classSubjectId",
                        "subjectMatterId",
                        "status",
                        "completedPercentage",
                        "startedAt",
                        "completedAt",
                        "updatedAt",
                    ],
                ),
                "class-subject-progress" => (
                    serialization::rows(app::progress(repo, session)?)?,
                    &[
                        "id",
                        "lessonSessionId",
                        "classSubjectMatterId",
                        "recordedAt",
                        "recordedByStaffId",
                        "completed",
                        "legacyPercentage",
                        "notes",
                    ],
                ),
                _ => return Err(Error::Missing),
            };
            filtering::resource(rows, method, action, input, fields)
        }
    }
}
