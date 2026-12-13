use crate::SchoolStore;
use crate::handlers::corrections;
use crate::request::body;
use crate::response::render;
use crate::shared::serialization::names;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::school_life::attendance::{Action, Occurrence};
use edaya_school::domain::{ClassId, Error, Instant, LessonId, Result, SheetId, YearId};
use edaya_school::services::Session;
use edaya_school::services::enrollment::placement;
use edaya_school::services::school_life::attendance;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Roster {
    class_group_id: ClassId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeacherRoster {
    class_group_id: ClassId,
    academic_year_id: YearId,
}

pub(crate) fn teacher_records(
    repo: &impl SchoolStore,
    session: &Session,
    input: Value,
) -> Result<Value> {
    let actor = &session.actor;
    let query = input
        .as_object()
        .filter(|o| o.len() == 1)
        .ok_or(Error::Invalid("Lesson sheet required"))?;
    let filter = query
        .get("sheetId")
        .ok_or(Error::Invalid("Lesson sheet required"))?;
    let ids = match filter {
        Value::Object(ops) if ops.len() == 1 => ops
            .get("$in")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or(Error::Invalid("Invalid sheet filter"))?,
        _ => std::slice::from_ref(filter),
    };
    if ids.len() > 500 {
        return Err(Error::Invalid("Too many sheets"));
    }
    let mut rows = vec![];
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        let lesson = id
            .as_str()
            .and_then(|v| v.strip_prefix("lesson:"))
            .ok_or(Error::Invalid("Lesson sheet required"))?;
        if !seen.insert(lesson) {
            continue;
        }
        let occurrence = Occurrence::Lesson {
            lesson_session_id: LessonId::new(lesson)?,
        };
        let records = attendance::teacher_records(repo, actor, &occurrence)?;
        rows.extend(corrections::records(repo, session, &records)?);
    }
    Ok(Value::Array(rows))
}

pub(crate) fn save_draft(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    render(attendance::change(
        repo,
        actor,
        Action::DraftSaved,
        body(input)?,
        now,
    )?)
}

pub(crate) fn submit(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    render(attendance::change(
        repo,
        actor,
        Action::Submitted,
        body(input)?,
        now,
    )?)
}

pub(crate) fn call(
    repo: &impl SchoolStore,
    session: &Session,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CallQuery {
        occurrence: Occurrence,
    }
    let q: CallQuery = body(input)?;
    let call = attendance::call(repo, actor, &q.occurrence, now)?;
    let sheet = call.sheet;
    let entries = if sheet.submitted() {
        call.records.iter().map(|r| &r.entry).collect::<Vec<_>>()
    } else {
        sheet.draft_entries.iter().collect()
    };
    Ok(
        json!({"key":sheet.id,"version":sheet.version,"submitted":sheet.submitted(),"entries":entries,
              "records":corrections::records(repo,session,&call.records)?,"students":names(&call.students)}),
    )
}

pub(crate) fn daily(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let mut query = input;
    query["kind"] = json!("daily");
    Ok(json!({"submitted":attendance::status(repo,actor,&body(query)?,now)?}))
}

pub(crate) fn overview(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let q: Roster = body(input)?;
    let (count, sheets) = attendance::overview(repo, actor, &q.class_group_id)?;
    let days = sheets
                .iter()
                .map(|s| json!({"id":s.id,"date":s.date.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"recordedCount":s.draft_entries.len()}))
                .collect::<Vec<_>>();
    Ok(json!({"studentCount":count,"days":days}))
}

pub(crate) fn detail(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    #[derive(Deserialize)]
    struct Detail {
        #[serde(rename = "sheetId")]
        sheet_id: SheetId,
    }
    let q: Detail = body(input)?;
    let call = attendance::detail(repo, actor, &q.sheet_id)?;
    let marks = if call.sheet.submitted() {
        call.records
            .iter()
            .map(|r| json!({"id":r.id,"studentId":r.entry.student_id,"status":r.entry.status}))
            .collect::<Vec<_>>()
    } else {
        call.sheet
            .draft_entries
            .iter()
            .map(|e| json!({"studentId":e.student_id,"status":e.status}))
            .collect()
    };
    Ok(
        json!({"classGroupId":call.sheet.class_group_id,"date":call.sheet.date.to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"students":names(&call.students),"marks":marks}),
    )
}

pub(crate) fn roster(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let q: Roster = body(input)?;
    let (_, students) = placement::roster(repo, actor, &q.class_group_id, None)?;
    Ok(json!({"students":names(&students) }))
}

pub(crate) fn teacher_roster(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
) -> Result<Value> {
    let q: TeacherRoster = body(input)?;
    let (mode, students) =
        placement::roster(repo, actor, &q.class_group_id, Some(&q.academic_year_id))?;
    Ok(
        json!({"attendanceMode":mode,"students":students.iter().map(|s|{
                let mut student=json!({"id":s.id,"firstName":s.first_name,"lastName":s.last_name});
                if let Some(url)=&s.photo_url { student["photoUrl"]=json!(url); }
                student
            }).collect::<Vec<_>>() }),
    )
}
