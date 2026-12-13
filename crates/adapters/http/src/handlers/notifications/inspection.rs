//! School and platform permissions are checked by their respective services.
//! Both return the same public delivery and inspection representations.
use crate::{request::body, response::render};
use chrono::SecondsFormat;
use edaya_school::{
    domain::{
        Result,
        access::authorization::Actor,
        notifications::delivery::{Attempt, Channel, Confirmation, Inspection, Page, Snapshot},
    },
    ports::notifications::{Deliveries, InspectionStore},
    services::notifications::delivery::{school_detail, school_list},
};
use serde_json::{Value, json};

pub(crate) fn list(repo: &impl InspectionStore, actor: &Actor, input: Value) -> Result<Value> {
    render_page(school_list(repo, actor, body(input)?)?)
}

pub(crate) fn detail(repo: &impl Deliveries, actor: &Actor, input: Value) -> Result<Value> {
    render_detail(school_detail(repo, actor, body(input)?)?)
}

const NOTICE: &str = "Attempt detail is no longer stored (it is deleted with the notification job). Only the delivery summary is available.";

fn omit_nulls(value: &mut Value) {
    match value {
        Value::Object(o) => {
            o.retain(|_, v| !v.is_null());
            for v in o.values_mut() {
                omit_nulls(v)
            }
        }
        Value::Array(a) => a.iter_mut().for_each(omit_nulls),
        _ => (),
    }
}

fn add_detail_level(out: &mut Value, full: bool) {
    if full {
        out["detail"] = json!("full")
    } else {
        out["detail"] = json!("summary_only");
        out["notice"] = json!(NOTICE)
    }
}

pub(crate) fn render_page(page: Page) -> Result<Value> {
    let mut items = Vec::with_capacity(page.items.len());
    for row in page.items {
        let mut item = render(row.delivery)?;
        add_detail_level(&mut item, row.full);
        item["channels"] = render(row.outcomes)?;
        items.push(item);
    }
    let mut out = json!({});
    out["items"] = Value::Array(items);
    if let Some(offset) = page.next_offset {
        out["nextOffset"] = json!(offset);
    }
    Ok(out)
}

fn attempt(a: &Attempt) -> Value {
    let accepted = matches!(a.status.as_str(), "sent" | "read");
    json!({
        "attemptId": a.attempt_id,
        "method": a.method,
        "destination": a.destination,
        "status": a.status,
        "accepted": accepted,
        "uncertain": matches!(a.status.as_str(), "sending" | "uncertain"),
        "providerMessageId": a.provider_message_id,
        "failureCode": if accepted { None } else { a.reason.as_ref() },
        "createdAt": a.created_at.to_rfc3339_opts(SecondsFormat::Millis, true),
        "updatedAt": a.updated_at.to_rfc3339_opts(SecondsFormat::Millis, true),
        "receipts": a.receipts,
    })
}

fn channel(c: &Channel) -> Result<Value> {
    let outcome = c.outcome();
    let mut out = render(&outcome)?;
    out["adapterChannel"] = json!(if c.channel.starts_with("push:") {
        "push"
    } else {
        c.channel.as_str()
    });
    out["status"] = json!(c.status);
    out["destination"] = json!(
        c.destination
            .as_ref()
            .or_else(|| c.attempts.last().and_then(|a| a.destination.as_ref()))
    );
    out["providerMessageId"] = json!(c.provider_message_id);
    out["uncertain"] = json!(outcome.confirmation == Confirmation::Uncertain);
    out["attempts"] = Value::Array(c.attempts.iter().map(attempt).collect());
    Ok(out)
}

fn snapshot(s: &Snapshot) -> Value {
    json!({
        "language": s.language,
        "content": {
            "push": {"title": s.title, "body": s.body},
            "email": {
                "subject": s.email_subject.as_ref().unwrap_or(&s.title),
                "body": s.email_body.as_ref().unwrap_or(&s.body),
            },
            "sms": {"body": s.sms_body.as_ref().unwrap_or(&s.body)},
        },
        "whatsapp": {"parameters": s.parameters},
    })
}

pub(crate) fn render_detail(item: Inspection) -> Result<Value> {
    let mut out = json!({
        "delivery": item.delivery,
        "contactsMasked": item.contacts_masked,
        "channels": [],
    });
    add_detail_level(&mut out, item.trail.is_some());
    if let Some(trail) = item.trail {
        out["job"] = render(trail.job)?;
        out["snapshot"] = snapshot(&trail.snapshot);
        out["channels"] = Value::Array(trail.channels.iter().map(channel).collect::<Result<_>>()?);
    }
    omit_nulls(&mut out);
    Ok(out)
}
