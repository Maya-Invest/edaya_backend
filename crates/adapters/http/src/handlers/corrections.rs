use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::domain::{
    corrections::{Action, Proposal},
    school_life::attendance::Record,
};
use edaya_school::{
    ports::corrections::Corrections,
    services::{Session, corrections as app},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(crate) fn accepts(path: &str) -> bool {
    matches!(
        path,
        "/core/commands/request-teacher-correction"
            | "/core/commands/revise-teacher-correction"
            | "/core/commands/withdraw-teacher-correction"
            | "/core/commands/reject-teacher-correction"
            | "/core/commands/approve-teacher-correction"
            | "/core/commands/publish-report-comment-correction"
            | "/core/queries/get-teacher-correction"
            | "/core/queries/list-teacher-corrections"
            | "/core/queries/get-teacher-workflow-state"
            | "/core/commands/correct-attendance-mark"
            | "/core/commands/record-attendance-departure"
            | "/core/commands/record-attendance-arrival"
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Eligibility {
    proposal: Proposal,
    legacy_receipt: Option<Receipt>,
}

#[derive(Deserialize)]
struct Receipt {
    command: String,
    body: Value,
}

fn context(c: app::Context) -> Value {
    let students = c
        .students
        .into_iter()
        .map(|(id, name)| json!({"id":id,"name":name}))
        .collect::<Vec<_>>();
    json!({"className":c.class_name,"teacherName":c.teacher,"students":students})
}

fn history(e: app::Events) -> Result<Value> {
    match e {
        app::Events::Report(events) => {
            let snapshot = |row| -> Result<Value> {
                let mut v = crate::handlers::reporting::reports::report(row)?;
                if let Some(a) = v["attendanceSummary"].as_object_mut() {
                    a.remove("total");
                    a.remove("attendanceRate");
                }
                Ok(v)
            };
            Ok(Value::Array(events.into_iter().map(|event|Ok(json!({"at":edaya_school::domain::documents::iso(event.at),"subjectId":event.subject_id,"action":"published_comment_revision","payload":{"documentStatus":"requested","snapshot":snapshot(event.snapshot)?,"previousSnapshot":snapshot(event.previous_snapshot)?}}))).collect::<Result<_>>()?))
        }
        app::Events::Book(events) => render(events),
        app::Events::Incident(events) => render(events),
        app::Events::Attendance(events) => render(events),
    }
}

pub(crate) fn official(
    repo: &impl Corrections,
    session: &Session,
    proposal: Proposal,
) -> Result<Value> {
    eligibility(
        repo,
        session,
        Eligibility {
            proposal,
            legacy_receipt: None,
        },
    )
}

fn eligibility(repo: &impl Corrections, session: &Session, q: Eligibility) -> Result<Value> {
    let legacy = match q.legacy_receipt {
        None => None,
        Some(row) => Some(match row.command.as_str() {
            "saveTeacherLogbook" => app::Receipt::Logbook(body(row.body)?),
            "requestTeacherCorrection" | "reviseTeacherCorrection" => {
                app::Receipt::Correction(body(row.body)?, row.command == "reviseTeacherCorrection")
            }
            _ => return Err(Error::Forbidden),
        }),
    };
    let e = app::eligibility(repo, &session.actor, q.proposal, legacy)?;
    let mut out = json!({"version":e.version,"locked":e.locked,"official":e.official,"context":context(e.context),"corrections":e.corrections,"history":history(e.history)?,"consequences":e.consequences});
    if let Some(value) = e.delivered {
        out["delivered"] = json!(value)
    }
    if let Some(rows) = e.historical {
        out["historicalReferences"] = Value::Array(
            rows.iter()
                .map(|item| json!({"matterId":item.class_subject_matter_id,"notes":item.notes}))
                .collect(),
        );
    }
    Ok(out)
}

fn detail(d: app::Detail) -> Result<Value> {
    let mut original = json!({"fieldNames":d.fields});
    if let Some(v) = d.document {
        original["documentOutcome"] = json!({"issuanceId":v.id,"status":v.status});
        if let Some(code) = v.failure_code {
            original["documentOutcome"]["failureCode"] = json!(code)
        }
    }
    if !d.hide_snapshot {
        original["snapshot"] = match d.snapshot {
            edaya_school::domain::corrections::Snapshot::Report(snapshot) => {
                let mut value = crate::handlers::reporting::reports::report(*snapshot)?;
                if let Some(fields) = value["attendanceSummary"].as_object_mut() {
                    fields.remove("attendanceRate");
                    fields.remove("total");
                }
                value
            }
            other => render(other)?,
        }
    }
    Ok(
        json!({"context":context(d.context),"correction":d.row,"original":original,"history":history(d.history)?,"allowedActions":{"approve":d.review,"reject":d.reject,"withdraw":d.withdraw,"publish":d.publish}}),
    )
}

fn options(values: BTreeMap<String, String>) -> Vec<Value> {
    let mut items = values.into_iter().collect::<Vec<_>>();
    items.sort_by(|a, b| a.1.cmp(&b.1));
    items
        .into_iter()
        .map(|(value, label)| json!({"value":value,"label":label}))
        .collect()
}

fn grade(row: app::GradeRequest) -> Result<Value> {
    let mut item = render(row.row)?;
    item["workflow"] = json!("grades");
    item["title"] = json!(row.title);
    item["targetId"] = item["assessmentId"].clone();
    item["classGroupId"] = json!(row.class_group_id);
    item["periodId"] = json!(row.period_id);
    item["studentIds"] = json!(row.student_ids);
    item["consequences"] = json!([]);
    Ok(item)
}

fn list(data: app::Queue) -> Result<Value> {
    let mut items = vec![];
    for (row, labels) in data.items {
        let mut item = match row {
            app::QueueRequest::Grade(r) => grade(*r)?,
            app::QueueRequest::Teacher(r) => {
                let title = match &r.before {
                    Proposal::Incident(p) => json!(p.title),
                    _ => json!(labels.class_name),
                };
                let mut item = render(r)?;
                item["title"] = title;
                item
            }
        };
        item.as_object_mut()
            .ok_or(Error::Storage)?
            .extend(context(labels).as_object().ok_or(Error::Storage)?.clone());
        items.push(item)
    }
    Ok(
        json!({"items":items,"total":data.total,"limit":data.limit,"offset":data.offset,"filters":{"classes":options(data.classes),"teachers":options(data.teachers),"students":options(data.students)}}),
    )
}

pub(crate) fn records(
    repo: &impl Corrections,
    session: &Session,
    records: &[Record],
) -> Result<Vec<Value>> {
    records
        .iter()
        .map(|r| {
            let mut row = render(r)?;
            if let Some(request) = app::personal_request(repo, &session.actor, r)? {
                row["pendingCorrection"] = render(request)?;
            }
            if r.departed_at.is_none() {
                row["departedAt"] = Value::Null
            }
            row["teacherExplanation"] = json!(r.entry.teacher_explanation);
            Ok(row)
        })
        .collect()
}

pub(crate) fn handle(
    repo: &impl edaya_school::ports::documents::Documents,
    session: &Session,
    path: &str,
    mut input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    match path {
        "/core/commands/request-teacher-correction"
        | "/core/commands/revise-teacher-correction" => render(app::submit(
            repo,
            actor,
            body(input)?,
            path.ends_with("revise-teacher-correction"),
            now,
        )?),
        "/core/commands/publish-report-comment-correction" => render(app::decide(
            repo,
            actor,
            body(input)?,
            Action::Publish,
            now,
        )?),
        "/core/commands/approve-teacher-correction" => render(app::decide(
            repo,
            actor,
            body(input)?,
            Action::Approve,
            now,
        )?),
        "/core/commands/reject-teacher-correction" => {
            render(app::decide(repo, actor, body(input)?, Action::Reject, now)?)
        }
        "/core/commands/withdraw-teacher-correction" => render(app::decide(
            repo,
            actor,
            body(input)?,
            Action::Withdraw,
            now,
        )?),
        "/core/queries/get-teacher-workflow-state" => eligibility(repo, session, body(input)?),
        "/core/queries/get-teacher-correction" => {
            let id = input["correctionId"]
                .as_str()
                .ok_or(Error::Invalid("Missing correction"))?;
            if let Some(d) = app::grade_detail(repo, actor, id)? {
                Ok(
                    json!({"correction":grade(d.request)?, "context":context(d.context),
                    "allowedActions":{"approve":d.actions.review,"reject":d.actions.review,
                        "withdraw":d.actions.withdraw,"publish":false},
                    "original":{}, "history":[]}),
                )
            } else {
                detail(app::detail(repo, actor, id)?)
            }
        }
        "/core/queries/list-teacher-corrections" => {
            entities::dated(&mut input, &["from", "to"])?;
            list(app::list(repo, actor, body(input)?)?)
        }
        "/core/commands/correct-attendance-mark" => {
            render(app::correct(repo, actor, body(input)?, now)?)
        }
        "/core/commands/record-attendance-arrival"
        | "/core/commands/record-attendance-departure" => {
            entities::dated(&mut input, &["occurredAt"])?;
            render(app::checkpoint(
                repo,
                actor,
                body(input)?,
                path.ends_with("arrival"),
                now,
            )?)
        }
        _ => Err(Error::Missing),
    }
}
