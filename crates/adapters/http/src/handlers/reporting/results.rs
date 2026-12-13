use crate::handlers::assessments::ranked;
use crate::request::body;
use crate::response::render;
use edaya_school::domain::reporting::results::{Contribution, Page, Section, SubjectQuery};
use edaya_school::domain::{Error, Instant, Result, StudentId};
use edaya_school::{
    ports::reporting::Results,
    services::{Session, reporting::results as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    matches!(
        (method, path),
        (
            "GET",
            "/core/guardian/results/overview"
                | "/core/guardian/results/subject"
                | "/core/guardian/calendar/occurrence"
                | "/core/students/history/grades"
        ) | ("POST", "/core/queries/get-guardian-period-results")
    )
}

fn milliseconds(at: Instant) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn mark(c: &Contribution) -> Value {
    let s = &c.sheet;
    let m = &c.mark;
    ranked(
        json!({"id":m.id,"assessmentId":s.id,"classSubjectId":s.class_subject_id,"subjectId":c.subject,"periodId":s.period_id,"title":s.title,"date":c.date().map(milliseconds),"score":m.score,"designation":m.designation,"coefficient":s.coefficient,"maxScore":s.max_score,"description":s.description,"kind":s.kind,"notes":m.notes,"grading":m.calculation,"originalEntry":m.original_entry}),
        c.rank,
    )
}

fn overview(data: app::PeriodResults, student: &StudentId, include: bool) -> Value {
    let report = data.report.as_ref();
    let mut value = json!({"studentId":student,"periodId":data.period.id,"academicYearId":data.period.academic_year_id,"classGroupId":data.class.id,"state":if report.is_some(){"published"}else{"provisional"},"reportId":report.map(|r|&r.id),"publishedAt":report.and_then(|r|r.published_at.map(milliseconds)),"teacherComment":report.and_then(|r|r.teacher_comment.as_ref()),"principalComment":report.and_then(|r|r.principal_comment.as_ref()),"calculationReady":data.ready,"average":data.average,"grading":data.grading,"sections":data.sections});
    if include {
        value["marks"] = Value::Array(data.marks.iter().map(mark).collect())
    }
    value
}

fn limit(input: &Value) -> Result<usize> {
    let Some(raw) = input.get("limit") else {
        return Ok(30);
    };
    raw.as_str()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| (1..=100).contains(n))
        .ok_or(Error::Invalid("Invalid limit"))
}

fn subject(repo: &impl Results, session: &Session, q: SubjectQuery, limit: usize) -> Result<Value> {
    let bad = Error::Invalid("Invalid subject marks cursor");
    let cursor = if let Some(token) = q.cursor {
        if token.len() > 4096 {
            return Err(bad);
        }
        let (date, id): (Option<String>, String) =
            serde_json::from_str(&token).map_err(|_| bad.clone())?;
        let at = date
            .as_ref()
            .map(|s| s.parse::<Instant>().map_err(|_| bad.clone()))
            .transpose()?;
        if at.map(milliseconds) != date || id.is_empty() {
            return Err(bad);
        }
        Some((at, id))
    } else {
        None
    };
    let mut data = app::family(repo, &session.actor, &q.student_id, &q.period_id)?;
    let section = Section::lookup(&data.sections, &q.subject_id);
    data.marks.retain(|row| {
        section.is_some_and(|s| {
            s.subject_id.as_ref() == Some(&row.subject)
                || s.class_subject_id.as_ref() == Some(&row.sheet.class_subject_id)
        })
    });
    data.marks
        .sort_by(|a, b| b.date().cmp(&a.date()).then(a.mark.id.cmp(&b.mark.id)));
    let mut items = data
        .marks
        .iter()
        .filter(|row| {
            cursor.as_ref().is_none_or(|(date, id)| {
                row.date() < *date || row.date() == *date && row.mark.id > *id
            })
        })
        .take(limit + 1)
        .map(mark)
        .collect::<Vec<_>>();
    let next = if items.len() > limit {
        items.truncate(limit);
        let last = items.last().ok_or(Error::Storage)?;
        Some(json!([last["date"], last["id"]]).to_string())
    } else {
        None
    };
    let focus = q
        .focus_mark_id
        .filter(|id| !items.iter().any(|row| row["id"] == *id))
        .and_then(|id| data.marks.iter().find(|row| row.mark.id == id))
        .map(mark);
    Ok(
        json!({"periodId":data.period.id,"periodName":data.period.name,"academicYearId":data.period.academic_year_id,"state":if data.report.is_some(){"published"}else{"provisional"},"section":section,"marks":items,"focusedMark":focus,"nextCursor":next}),
    )
}

fn note(value: Option<String>) -> String {
    let value = value.as_deref().unwrap_or_default().trim();
    if !value.starts_with(r#"{"edayaLogbook":"#) {
        return value.into();
    }
    let Ok(v) = serde_json::from_str::<Value>(value) else {
        return String::new();
    };
    let book = &v["edayaLogbook"];
    std::iter::once(&book["content"])
        .chain(book["objectives"].as_array().into_iter().flatten())
        .chain(std::iter::once(&book["homework"]))
        .filter_map(|s| s.as_str().map(str::trim).filter(|s| !s.is_empty()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn occurrence(o: app::Occurrence) -> Value {
    let e = o.event;
    let attendance=o.record.map(|m|json!({"id":m.id,"date":e.starts_at.date_naive(),"status":m.entry.status,"justificationStatus":m.justification_status,"reason":m.review.reason,"lessonSessionId":e.id}));
    let content = note(o.note);
    let logbook = if content.is_empty() && o.chapters.is_empty() {
        None
    } else {
        let chapters = o
            .chapters
            .into_iter()
            .map(
                |(name, completed, notes)| json!({"name":name,"completed":completed,"notes":notes}),
            )
            .collect::<Vec<_>>();
        Some(json!({"content":content,"chapters":chapters}))
    };
    let mark=o.result.map(|r|ranked(json!({"assessmentId":r.mark.assessment_id,"score":r.mark.score,"maxScore":r.maximum,"designation":r.mark.designation,"grading":r.mark.calculation,"originalEntry":r.mark.original_entry}),r.rank));
    let assessment=o.assessment.map(|s|json!({"description":s.description,"maxScore":s.max_score,"coefficient":s.coefficient,"mark":mark}));
    json!({"id":e.id,"kind":e.kind,"title":e.title,"startsAt":milliseconds(e.starts_at),"endsAt":milliseconds(e.ends_at),"classSubjectId":e.class_subject_id,"subjectLabel":e.subject_label,"status":e.status,"attendance":attendance,"logbook":logbook,"assessment":assessment})
}

fn history(repo: &impl Results, session: &Session, input: Value) -> Result<Value> {
    let student = body::<StudentId>(input["studentId"].clone())?;
    let subject = input
        .get("subject")
        .cloned()
        .map(body::<String>)
        .transpose()?;
    let limit = limit(&input)?;
    let bad = Error::Invalid("Invalid student history cursor");
    let after = if let Some(cursor) = input.get("cursor") {
        let (tab, child, filter, day, id): (String, String, Option<String>, String, String) =
            serde_json::from_str(cursor.as_str().ok_or(bad.clone())?).map_err(|_| bad.clone())?;
        if tab != "grades" || child != student.as_str() || subject != filter || id.is_empty() {
            return Err(bad);
        }
        Some((day, id))
    } else {
        None
    };
    let q = Page {
        student,
        subject,
        limit,
        after,
    };
    let mut page = app::history(repo, &session.actor, &q)?;
    let next = if page.items.len() > limit {
        page.items.truncate(limit);
        let last = page.items.last().ok_or(Error::Storage)?;
        Some(json!(["grades", q.student, q.subject, last.date, last.id]).to_string())
    } else {
        None
    };
    let mut out = render(page)?;
    out["nextCursor"] = json!(next);
    Ok(out)
}

pub(crate) fn handle(
    repo: &impl Results,
    session: &Session,
    _method: &str,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    match path {
        "/core/guardian/calendar/occurrence" => Ok(
            json!({"occurrence":app::occurrence(repo,&session.actor,body(input)?,now)?.map(occurrence)}),
        ),
        "/core/students/history/grades" => history(repo, session, input),
        "/core/guardian/results/subject" => {
            let size = limit(&input)?;
            subject(repo, session, body(input)?, size)
        }
        "/core/queries/get-guardian-period-results" | "/core/guardian/results/overview" => {
            let student = body::<StudentId>(input["studentId"].clone())?;
            let period = input["periodId"]
                .as_str()
                .ok_or(Error::Invalid("Missing period"))?;
            let data = app::family(repo, &session.actor, &student, period)?;
            Ok(overview(
                data,
                &student,
                path.ends_with("get-guardian-period-results"),
            ))
        }
        _ => Err(Error::Missing),
    }
}
