use crate::handlers::documents;
use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::domain::{
    documents::iso,
    feedback::{Filter, State},
};
use edaya_school::{
    ports::feedback::Feedback,
    services::{
        Session,
        feedback::{self as app, Edit},
    },
};
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    method == "GET"
        && matches!(
            path,
            "/core/guardian/feedback/campaigns"
                | "/core/staff/feedback/campaigns"
                | "/core/staff/feedback/options"
                | "/core/staff/feedback/teacher-targets"
                | "/core/staff/feedback/history"
                | "/core/staff/feedback/history/export"
                | "/core/teacher/feedback/summaries"
        )
        || method == "POST"
            && (path.starts_with("/core/queries/") || path.starts_with("/core/commands/"))
            && path.contains("-family-feedback-")
}

fn present(mut v: Value) -> Value {
    if let Some(obj) = v.as_object_mut() {
        obj.retain(|_, item| !item.is_null())
    }
    v
}

fn summary(s: app::Summary) -> Result<Value> {
    let mut v = render(&s.campaign)?;
    v["classCount"] = json!(s.campaign.class_group_ids.len());
    v["templateTitle"] = json!(s.title);
    v["allowComment"] = json!(s.comments);
    v["targetCount"] = json!(s.targets);
    v["eligibleSlotCount"] = json!(s.slots);
    v["completedSlotCount"] = json!(s.completed);
    Ok(v)
}

fn info(t: app::TargetInfo) -> Result<Value> {
    let mut v = render(t.target)?;
    v["eligibleSlotCount"] = json!(t.counts.eligible_slot_count);
    v["completedSlotCount"] = json!(t.counts.completed_slot_count);
    v["commentCount"] = json!(t.counts.comment_count);
    v["hasSnapshot"] = json!(t.snapshot);
    v["canModerate"] = json!(t.moderate);
    Ok(v)
}

fn available(row: app::Available) -> Value {
    let c = row.campaign;
    let completed = row.items.iter().filter(|v| v.completed.is_some()).count();
    let pending = row.items.iter().filter(|v| v.state == "open").count();
    let targets=row.items.into_iter().map(|v|present(json!({
        "targetId":v.target_id,"studentId":v.student,"studentName":v.name,"teacherName":v.teacher,
        "subjectName":v.subject,"className":v.class,"slotId":v.slot_id,"slotState":v.state,"completedAt":v.completed.map(iso)
    }))).collect::<Vec<_>>();
    present(
        json!({"campaignId":c.id,"title":c.title,"status":c.status,"closesAt":c.closes_at.map(iso),"allowComment":row.comments,
        "totalTargets":targets.len(),"completedTargets":completed,"pendingTargets":pending,"targets":targets}),
    )
}

fn report(r: app::Report, staff: bool, brief: bool) -> Value {
    let t = r.target;
    let c = r.campaign;
    let mut v = present(
        json!({"targetId":t.id,"campaignId":c.id,"campaignTitle":c.title,"academicYearId":c.academic_year_id,"academicPeriodId":c.academic_period_id,
        "classGroupId":t.class_group_id,"classSubjectId":t.class_subject_id,"className":t.class_name_snapshot,"subjectName":t.subject_name_snapshot,
        "publishedAt":c.published_at.map(iso),"eligibleSlotCount":r.counts.eligible_slot_count,"completedSlotCount":r.counts.completed_slot_count}),
    );
    if staff {
        v["teacherName"] = json!(t.teacher_name_snapshot);
        v["campaignStatus"] = json!(c.status);
        if let Some(o) = c.opens_at {
            v["opensAt"] = json!(iso(o))
        }
        if let Some(o) = c.closes_at {
            v["closesAt"] = json!(iso(o))
        }
        v["responseRate"] = Value::Null;
        v["overallSuppressed"] = Value::Null;
    }
    if let Some(s) = r.published {
        v["publishedAt"] = json!(iso(s.published_at));
        v["responseRate"] = json!(s.payload.response_rate);
        v["overallSuppressed"] = json!(s.payload.overall_suppressed);
        if !brief {
            v["questions"] = json!(s.payload.questions)
        }
        if let Some(text) = s.payload.themes
            && (!brief || !s.payload.overall_suppressed)
        {
            v["themes"] = json!(text)
        }
    }
    v
}

fn history(repo: &impl Feedback, s: &Session, q: Filter, export: bool) -> Result<Value> {
    let a = &s.actor;
    let p = a.profile();
    let scope = documents::sha(
        &serde_json::to_vec(&(
            &p.school_id,
            p.kind,
            &p.subject_id,
            &p.actor_id,
            a.year(),
            &q.academic_year_id,
            q.lang.as_deref().unwrap_or("fr"),
            q.status,
            q.q.as_deref().unwrap_or(""),
        ))
        .map_err(|_| Error::Storage)?,
    );
    let mut rows = app::list(repo, a, &q)?;
    let search = q.q.unwrap_or_default().trim().to_lowercase();
    rows.retain(|v| {
        v.campaign.title.to_lowercase().contains(&search)
            || v.title.to_lowercase().contains(&search)
            || json!(v.campaign.status)
                .as_str()
                .is_some_and(|status| status.contains(&search))
    });
    let total = rows.len();
    let mut next = None;
    if !export {
        if let Some(cursor) = q.cursor {
            let invalid = || Error::Invalid("Invalid campaign history cursor");
            let (key, at, id): (String, Instant, String) =
                serde_json::from_str(&cursor).map_err(|_| invalid())?;
            if scope != key || id.is_empty() || cursor.len() > 4096 {
                return Err(invalid());
            }
            rows.retain(|r| (r.campaign.created_at, &r.campaign.id) < (at, &id))
        }
        if rows.len() > 30 {
            rows.truncate(30);
            let c = &rows.last().ok_or(Error::Storage)?.campaign;
            next = Some(
                json!([
                    scope,
                    c.created_at
                        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true),
                    c.id
                ])
                .to_string(),
            )
        }
    }
    let items=rows.into_iter().map(|s|{
        let c=s.campaign;
        present(json!({"id":c.id,"title":c.title,"templateTitle":s.title,"allowComment":s.comments,"status":c.status,"academicYearId":c.academic_year_id,"academicPeriodId":c.academic_period_id,
            "classCount":c.class_group_ids.len(),"targetCount":s.targets,"eligibleSlotCount":s.slots,"completedSlotCount":s.completed,"opensAt":c.opens_at.map(iso),"closesAt":c.closes_at.map(iso),"publishedAt":c.published_at.map(iso)}))
    }).collect::<Vec<_>>();
    Ok(if export {
        json!({"items":items})
    } else {
        json!({"items":items,"total":total,"nextCursor":next})
    })
}

pub(crate) fn handle(
    repo: &impl Feedback,
    s: &Session,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let a = &s.actor;
    let required = |k: &str| {
        input[k]
            .as_str()
            .ok_or(Error::Invalid("Missing feedback identifier"))
    };
    let page = |items: Vec<Value>| {
        if path.starts_with("/core/queries/") {
            Value::Array(items)
        } else {
            json!({"items":items})
        }
    };
    match path {
        "/core/queries/list-family-feedback-templates" => render(app::templates(
            repo,
            a,
            input["includeArchived"].as_bool().unwrap_or(false),
        )?),
        "/core/queries/get-family-feedback-template" => {
            render(app::get_template(repo, a, required("id")?)?)
        }
        "/core/commands/create-family-feedback-template"
        | "/core/commands/update-family-feedback-template"
        | "/core/commands/archive-family-feedback-template" => {
            let verb = if path.contains("create-") {
                Edit::Create
            } else if path.contains("archive-") {
                Edit::Archive
            } else {
                Edit::Update
            };
            render(app::edit_template(repo, a, verb, body(input)?, now)?)
        }
        "/core/queries/list-family-feedback-campaigns" | "/core/staff/feedback/campaigns" => {
            Ok(page(
                app::list(repo, a, &body(input)?)?
                    .into_iter()
                    .map(summary)
                    .collect::<Result<_>>()?,
            ))
        }
        "/core/queries/get-family-feedback-campaign" => {
            let d = app::details(repo, a, required("id")?)?;
            let mut v = summary(d.summary)?;
            v["template"] = render(d.template)?;
            if let Some(f) = d.frozen {
                v["templateSnapshot"] = render(f)?
            }
            v["targets"] = Value::Array(d.targets.into_iter().map(info).collect::<Result<_>>()?);
            Ok(v)
        }
        "/core/queries/preview-family-feedback-audience" => {
            render(app::preview(repo, a, body(input)?, now)?)
        }
        "/core/commands/submit-family-feedback-response" => {
            render(app::submit(repo, a, body(input)?, now)?)
        }
        "/core/commands/save-family-feedback-theme-draft" => {
            info(app::moderate(repo, a, body(input)?, now)?)
        }
        "/core/queries/list-family-feedback-comments" => {
            let id = required("campaignId")?;
            let tid = required("targetId")?;
            Ok(json!({"campaignId":id,"targetId":tid,"comments":app::comments(repo,a,id,tid,now)?}))
        }
        "/core/queries/get-family-feedback-aggregate-review" => {
            let id = required("campaignId")?;
            let r = app::review(repo, a, id, input["targetId"].as_str())?;
            let mut targets = vec![];
            for (t, payload) in r.targets {
                let mut v = render(payload)?;
                v["targetId"] = json!(t.id);
                v["classGroupId"] = json!(t.class_group_id);
                v["classSubjectId"] = json!(t.class_subject_id);
                v["teacherId"] = json!(t.teacher_id);
                v["subjectId"] = json!(t.subject_id);
                v["className"] = json!(t.class_name_snapshot);
                v["subjectName"] = json!(t.subject_name_snapshot);
                v["teacherName"] = json!(t.teacher_name_snapshot);
                targets.push(v);
            }
            Ok(
                json!({"campaignId":id,"status":r.status,"allowComment":r.allow_comment,"targets":targets}),
            )
        }
        "/core/guardian/feedback/campaigns"
        | "/core/queries/list-guardian-family-feedback-campaigns" => {
            let student = input.get("studentId").cloned().map(body).transpose()?;
            Ok(page(
                app::available(repo, a, student)?
                    .into_iter()
                    .map(available)
                    .collect(),
            ))
        }
        "/core/queries/get-guardian-family-feedback-questionnaire" => {
            let lang = required("locale")?;
            if !matches!(lang, "en" | "fr") {
                return Err(Error::Invalid("Unknown locale"));
            }
            let copy: Value = serde_json::from_str(include_str!(
                "../../../../../data/catalogs/feedback-copy.json"
            ))
            .map_err(|_| Error::Storage)?;
            let (c, f, t) = app::questionnaire(
                repo,
                a,
                required("campaignId")?,
                required("targetId")?,
                body(input["studentId"].clone())?,
            )?;
            let mut v = present(
                json!({"campaignId":c.id,"targetId":t.target_id,"studentId":t.student,"slotId":t.slot_id,"slotState":t.state,
                "closesAt":c.closes_at.map(iso),"allowComment":f.allow_comment,"templateTitle":f.title,"templateDescription":f.description,
                "context":{"campaignTitle":c.title,"studentName":t.name,"teacherName":t.teacher,"subjectName":t.subject,"className":t.class},
                "copy":copy[lang]}),
            );
            if t.state == "open" {
                v["questions"] = render(f.questions)?
            }
            if let Some(at) = t.completed {
                v["receipt"] = json!({"status":"completed","completedAt":iso(at)})
            }
            Ok(v)
        }
        "/core/teacher/feedback/summaries"
        | "/core/queries/list-teacher-family-feedback-results"
        | "/core/staff/feedback/teacher-targets" => {
            let staff = path.starts_with("/core/staff");
            let brief = !path.starts_with("/core/queries");
            Ok(page(
                app::reports(repo, a, body(input)?, staff)?
                    .into_iter()
                    .map(|r| report(r, staff, brief))
                    .collect(),
            ))
        }
        "/core/queries/get-teacher-family-feedback-result" => {
            let tid = required("targetId")?;
            app::reports(repo, a, Filter::default(), false)?
                .into_iter()
                .find(|r| r.target.id == tid)
                .map(|r| report(r, false, false))
                .ok_or(Error::Forbidden)
        }
        "/core/staff/feedback/history" | "/core/staff/feedback/history/export" => {
            history(repo, s, body(input)?, path.ends_with("/export"))
        }
        "/core/staff/feedback/options" => {
            let options = app::options(repo, a, body(input)?)?;
            let templates=options.forms.into_iter().map(|f|json!({"id":f.id,"title":f.title,"description":f.description,"questionCount":f.questions.len(),"allowComment":f.allow_comment,"isDefault":f.is_default})).collect::<Vec<_>>();
            let classes=options.groups.into_iter().map(|(c,teachers,students)|json!({"id":c.id,"name":c.name,"gradeLevelId":c.grade_level_id,"subjectTeacherCount":teachers,"activeStudentCount":students})).collect::<Vec<_>>();
            Ok(json!({"templates":templates,"classGroups":classes}))
        }
        _ => {
            let to = match path {
                "/core/commands/create-family-feedback-campaign" => Some(State::Draft),
                "/core/commands/update-family-feedback-campaign" => None,
                "/core/commands/schedule-family-feedback-campaign" => Some(State::Scheduled),
                "/core/commands/open-family-feedback-campaign" => Some(State::Open),
                "/core/commands/close-family-feedback-campaign" => Some(State::Closed),
                "/core/commands/cancel-family-feedback-campaign" => Some(State::Cancelled),
                "/core/commands/publish-family-feedback-campaign" => Some(State::Published),
                "/core/commands/archive-family-feedback-campaign" => Some(State::Archived),
                _ => return Err(Error::Missing),
            };
            entities::dated(&mut input, &["opensAt", "closesAt"])?;
            summary(app::change_campaign(repo, a, to, body(input)?, now)?)
        }
    }
}
