use super::{Error, Result, Value, json, render};
use chrono::SecondsFormat;
use edaya_application::delivery::InboxPage;
use edaya_domain::{Instant, delivery::*};

const NOTICE: &str = "Attempt detail is no longer stored (it is deleted with the notification job). Only the delivery summary is available.";
fn omit_empty(value: &mut Value) {
    match value {
        Value::Object(o) => {
            o.retain(|_, v| !v.is_null());
            for v in o.values_mut() {
                omit_empty(v)
            }
        }
        Value::Array(a) => a.iter_mut().for_each(omit_empty),
        _ => (),
    }
}
fn detail(out: &mut Value, full: bool) {
    if full {
        out["detail"] = json!("full")
    } else {
        out["detail"] = json!("summary_only");
        out["notice"] = json!(NOTICE)
    }
}
pub fn page(p: Page) -> Result<Value> {
    let mut items = Vec::new();
    for r in p.items {
        let mut v = render(r.delivery)?;
        detail(&mut v, r.full);
        v["channels"] = render(r.outcomes)?;
        items.push(v);
    }
    let mut out = json!({"items":items});
    if let Some(n) = p.next_offset {
        out["nextOffset"] = json!(n)
    }
    Ok(out)
}
fn attempt(a: &Attempt) -> Value {
    let accepted = matches!(a.status.as_str(), "sent" | "read");
    json!({"attemptId":a.attempt_id,"method":a.method,"destination":a.destination,"status":a.status,
           "accepted":accepted,"uncertain":matches!(a.status.as_str(),"sending"|"uncertain"),
           "providerMessageId":a.provider_message_id,"failureCode":if accepted{None}else{a.reason.as_ref()},
           "createdAt":a.created_at.to_rfc3339_opts(SecondsFormat::Millis,true),
           "updatedAt":a.updated_at.to_rfc3339_opts(SecondsFormat::Millis,true),"receipts":a.receipts})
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
pub fn inspect(i: Inspection) -> Result<Value> {
    let mut out = json!({"delivery":i.delivery,"contactsMasked":i.contacts_masked,"channels":[]});
    detail(&mut out, i.trail.is_some());
    if let Some(t) = i.trail {
        let s = t.snapshot;
        out["job"] = render(t.job)?;
        out["snapshot"] = json!({"language":s.language,
            "content":{"push":{"title":s.title,"body":s.body},
            "email":{"subject":s.email_subject.as_ref().unwrap_or(&s.title),"body":s.email_body.as_ref().unwrap_or(&s.body)},
            "sms":{"body":s.sms_body.as_ref().unwrap_or(&s.body)}},
            "whatsapp":{"parameters":s.parameters}});
        out["channels"] = Value::Array(t.channels.iter().map(channel).collect::<Result<_>>()?);
    }
    omit_empty(&mut out);
    Ok(out)
}
pub fn query(input: &Value) -> Result<(u32, Option<(Instant, String)>)> {
    let limit = input
        .get("limit")
        .map(|v| {
            v.as_str()
                .and_then(|s| s.parse::<u32>().ok())
                .ok_or(Error::Invalid("Invalid inbox query"))
        })
        .transpose()?
        .unwrap_or(30);
    let cursor = input
        .get("cursor")
        .map(|v| {
            let invalid = Error::Invalid("Invalid inbox cursor");
            let (at, id): (String, String) =
                serde_json::from_str(v.as_str().ok_or(invalid.clone())?)
                    .map_err(|_| invalid.clone())?;
            if !at.ends_with('Z') || id.is_empty() {
                return Err(invalid);
            }
            Ok((at.parse().map_err(|_| invalid)?, id))
        })
        .transpose()?;
    Ok((limit, cursor))
}
pub fn inbox(page: InboxPage) -> Result<Value> {
    let cursor = page
        .items
        .last()
        .filter(|_| page.more)
        .map(|v| json!([v.at, v.id]).to_string());
    Ok(json!({"items":page.items,"nextCursor":cursor,"unreadCount":page.unread_count}))
}
