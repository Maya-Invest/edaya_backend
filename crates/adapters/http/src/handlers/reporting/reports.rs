use crate::request::body;
use crate::response::render;
use crate::shared::filtering;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use edaya_school::domain::reporting::results::{Report, RosterQuery};
use edaya_school::domain::{Error, Instant, Result, SchoolId};
use edaya_school::{
    ports::reporting::Reports,
    services::{Session, reporting::reports as app},
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    path.starts_with("/core/entities/results/")
        || method == "GET" && path == "/core/reports/class-roster"
        || method == "POST"
            && matches!(
                path,
                "/core/queries/get-published-report-card-count"
                    | "/core/commands/generate-report-card-result"
                    | "/core/commands/write-homeroom-report-comment"
                    | "/core/commands/write-report-card-section-comments"
                    | "/core/commands/publish-report-card-result"
            )
}

pub(crate) fn report(row: Report) -> Result<Value> {
    fn snapshot(v: &mut Value) {
        if let Some(s) = v.as_object_mut() {
            s.remove("publicationHistory");
            s.remove("revisedDraft");
        }
        if let Some(s) = v
            .get_mut("attendanceSummary")
            .and_then(Value::as_object_mut)
        {
            s.remove("attendanceRate");
            s.remove("total");
        }
    }
    let mut value = render(row)?;
    if let Some(revision) = value.get_mut("revisedDraft") {
        snapshot(revision)
    }
    if let Some(history) = value
        .get_mut("publicationHistory")
        .and_then(Value::as_array_mut)
    {
        for v in history {
            snapshot(v)
        }
    }
    Ok(value)
}

fn roster(repo: &impl Reports, session: &Session, mut q: RosterQuery) -> Result<Value> {
    let bad = Error::Invalid("Invalid class report roster cursor");
    let cursor = q.cursor.take();
    let input = serde_json::to_vec(&(session.actor.profile(), session.actor.year(), &q))
        .map_err(|_| Error::Storage)?;
    let scope = B64.encode(ring::digest::digest(&ring::digest::SHA256, &input));
    let after = if let Some(token) = cursor {
        if token.len() > 4096 {
            return Err(bad);
        }
        let (key, name, id): (String, String, String) =
            serde_json::from_str(&token).map_err(|_| bad.clone())?;
        if scope != key || id.is_empty() {
            return Err(bad);
        }
        Some((name, id))
    } else {
        None
    };
    let mut page = app::roster(repo, &session.actor, &q, after)?;
    let mut next = None;
    if page.items.len() > 30 {
        page.items.truncate(30);
        let (name, pupil, _) = page.items.last().ok_or(Error::Storage)?;
        next = Some(json!([scope, name, pupil.id]).to_string())
    }
    let items=page.items.into_iter().map(|(name,s,row)|{
let report=row.map(|r|json!({"id":r.id,"status":r.status,"hasComment":r.teacher_comment.is_some_and(|t|!t.trim().is_empty()),"overallAverage":r.overall_average,"grading":r.grading,"rank":r.rank,"classSize":r.class_size}));
json!({"studentName":name,"studentId":s.id,"photoUrl":s.photo_url,"report":report})
}).collect::<Vec<_>>();
    Ok(
        json!({"items":items,"totals":{"generatedCount":page.generated,"publishedCount":page.published,"commentFilledCount":page.filled,"remainingFields":page.remaining},"matchedPupils":page.matched,"missingValues":page.missing_values,"missingGrading":page.missing_grading,"nextCursor":next}),
    )
}

pub(crate) fn handle(
    repo: &impl edaya_school::ports::documents::Documents,
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    if let Some(key) = path.strip_prefix("/core/entities/results/") {
        let values = app::list(repo, actor)?
            .into_iter()
            .map(report)
            .collect::<Result<Vec<_>>>()?;
        return filtering::resource(
            values,
            method,
            key,
            input,
            &[
                "id",
                "studentId",
                "classGroupId",
                "periodId",
                "gradeLevelId",
                "academicYearId",
                "status",
                "generatedAt",
                "publishedAt",
                "calculationStale",
                "rank",
                "overallAverage",
            ],
        );
    }
    match path {
        "/core/reports/class-roster" => roster(repo, session, body(input)?),
        "/core/queries/get-published-report-card-count" => {
            let id: SchoolId = body(input["schoolId"].clone())?;
            if actor.profile().school_id != id {
                return Err(Error::Forbidden);
            }
            Ok(json!({"count":app::list(repo,actor)?.iter().filter(|r|r.published()).count()}))
        }
        "/core/commands/generate-report-card-result" => {
            report(app::generate(repo, actor, body(input)?, now)?)
        }
        "/core/commands/publish-report-card-result" => {
            report(app::publish(repo, actor, body(input)?, now)?)
        }
        "/core/commands/write-homeroom-report-comment"
        | "/core/commands/write-report-card-section-comments" => report(app::comment(
            repo,
            actor,
            body(input)?,
            path.ends_with("section-comments"),
            now,
        )?),
        _ => Err(Error::Missing),
    }
}
