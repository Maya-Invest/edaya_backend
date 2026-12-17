mod audit;
pub(crate) mod integration;
mod queries;
pub(crate) mod school;
pub mod support;

use crate::handlers::notifications::inspection;
use crate::request::body;
use crate::request::uuid_format;
use crate::response::render;
use crate::shared::permissions::permissions;
pub use audit::audit_action;
use edaya_platform::domain::{ActorId, Error, Instant, Principal, Result};
use edaya_platform::domain::{Change, Changed, OperatorCommand, SettingsCommand};
use edaya_platform::{
    ports::Administration,
    services::{Attention, Metrics, Platform},
};
use percent_encoding::percent_decode_str;
use queries::{directory, organizations};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
pub struct PlatformRequest {
    pub method: String,
    pub path: String,
    pub principal: Principal,
    pub body: Value,
}

fn iso(at: Instant) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn attention(a: Attention) -> Value {
    json!({"jobs":a.jobs,"support":a.support,"schools":a.schools})
}

fn metrics(m: Metrics, now: Instant) -> Result<Value> {
    let mut v = render(m.usage)?;
    v["asOf"] = json!(iso(now));
    v["timeZone"] = json!("UTC");
    v["invitationCohort"] = render(m.cohort)?;
    v["invitationCohort"]["from"] = json!(iso(m.from));
    v["invitationCohort"]["to"] = json!(iso(now));
    Ok(v)
}

pub fn dispatch(repo: &impl Administration, req: PlatformRequest, now: Instant) -> Result<Value> {
    if req.method == "POST" {
        if let Some(path) = req.path.strip_prefix("/core/platform/support/")
            && !path.contains('/')
            && path != "finish"
        {
            return support::handle(repo, &req.principal, None, path, req.body, now);
        }
        if req.path == "internal-finish-support" {
            return support::handle(repo, &req.principal, None, "finish", req.body, now);
        }
        if req.path == "internal-school-preferences" {
            return school::preferences(repo, &req.principal, req.body, now);
        }
        if req.path == "internal-school-support" {
            return school::support(repo, &req.principal, req.body, now);
        }
    }
    let service = Platform::open(repo, &req.principal)?;
    let user = service.me();
    let input = req.body;
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/core/platform/notification-deliveries/list") => {
            inspection::render_page(service.notification_list(body(input)?, now)?)
        }
        ("POST", "/core/platform/notification-deliveries/inspect") => {
            inspection::render_detail(service.notification_detail(body(input)?, now)?)
        }
        ("POST", path) if path.starts_with("/core/platform/integrations/") => integration::handle(
            &service,
            path.trim_start_matches("/core/platform/integrations/"),
            input,
            now,
        ),
        ("POST", "/core/platform/accounts/inspect") => {
            render(service.inspect_account(body(input)?)?)
        }
        ("POST", "/core/platform/accounts/revoke-sessions") => {
            render(service.revoke_account(body(input)?)?)
        }
        ("POST", "internal-finish-inspection") => {
            let (q, result) = body(input)?;
            render(service.finish_account(q, result, now)?)
        }
        ("POST", "/core/platform/activity/list") => {
            Ok(json!({"items":service.activity(body(input)?)?}))
        }
        ("POST", "/core/platform/operations/list") => {
            Ok(json!({"items":service.operations(body(input)?)?}))
        }
        ("POST", "/core/platform/operations/retry") => {
            changed(service.change(Change::Retry(body(input)?), now)?)
        }
        ("POST", "/core/platform/organizations/save") => {
            if ["email", "address", "phone"]
                .iter()
                .any(|key| input["organization"].get(key).is_none())
            {
                return Err(Error::Invalid("Missing organization fields"));
            }
            changed(service.change(Change::Organization(body(input)?), now)?)
        }
        ("POST", "/core/platform/schools/update") => {
            if input.get("organizationId").is_none() {
                return Err(Error::Invalid("Missing organization selection"));
            }
            changed(service.change(Change::School(body(input)?), now)?)
        }
        ("GET", "/core/authorization/permission-catalog") => permissions(),
        ("POST", "/core/platform-users") => {
            let q: edaya_platform::domain::operators::accounts::CreateOperator = body(input)?;
            render(service.operator_request(q)?)
        }
        ("POST", "internal-finish-operator") => {
            let (q, account) = body(input)?;
            render(service.finish_operator(q, account, now)?)
        }
        ("GET", "/core/platform-users") => render(service.operators()?),
        ("POST", "/core/platform/settings/get") => {
            if input != json!({}) {
                return Err(Error::Invalid("Invalid settings request"));
            }
            render(service.settings()?)
        }
        ("POST", "/core/platform/settings/update") => {
            for key in ["notifyEmail", "notifyPush", "notifySms", "notifyWhatsapp"] {
                if input["settings"].get(key).is_some_and(Value::is_null) {
                    return Err(Error::Invalid("Invalid notification preference"));
                }
            }
            let change: SettingsCommand = body(input)?;
            changed(service.change(Change::Settings(change), now)?)
        }
        ("POST", "/core/platform/operators/update") => {
            let update: OperatorCommand = body(input)?;
            changed(service.change(Change::Operator(update), now)?)
        }
        ("POST", path)
            if path.starts_with("/core/platform-users/") && path.ends_with("/deactivate") =>
        {
            let id = path
                .strip_prefix("/core/platform-users/")
                .and_then(|s| s.strip_suffix("/deactivate"))
                .filter(|id| !id.contains('/'))
                .ok_or(Error::Missing)?;
            let id = ActorId::new(
                &percent_decode_str(id)
                    .decode_utf8()
                    .map_err(|_| Error::Invalid("Invalid operator"))?,
            )?;
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct Deactivate {
                request_id: String,
                revision: u32,
                reason: String,
            }
            let q: Deactivate = body(input)?;
            if !uuid_format(&q.request_id) {
                return Err(Error::Invalid("Invalid deactivation request"));
            }
            changed(service.deactivate(id, q.request_id, q.revision, q.reason, now)?)
        }
        ("GET", "/core/platform/me") => Ok(
            json!({"kind":"platform","actorId":user.id,"subjectId":user.subject_id,
            "email":user.email,"permissions":user.permissions,"assuranceLevel":req.principal.assurance}),
        ),
        ("POST", "/core/platform/schools/list" | "/core/platform/schools/with-organizations") => {
            let labels = req.path.ends_with("/with-organizations");
            let query = directory(input, false)?;
            let page = service.schools(&query, labels)?;
            let mut items = vec![];
            for (row, effective, org) in page.rows {
                let mut item = render(row)?;
                item["effective"] = render(effective)?;
                if labels {
                    item["organization"] = render(org)?;
                }
                items.push(item);
            }
            Ok(json!({"items":items,"offset":query.offset,"total":page.total}))
        }
        ("POST", "/core/platform/schools/lookup") => {
            let query = directory(input, true)?;
            let (rows, total) = service.lookup(&query)?;
            let items = rows
                .iter()
                .map(|r| {
                    json!({"id":r.id,"name":r.name,"shortName":r.short_name,
                "country":r.country,"city":r.city})
                })
                .collect::<Vec<_>>();
            Ok(json!({"items":items,"offset":query.offset,"total":total}))
        }
        ("POST", "/core/platform/organizations/list") => {
            let query = organizations(input)?;
            Ok(json!({"items":service.organizations(&query)?,"offset":query.offset}))
        }
        ("POST", "/core/platform/metrics/deliveries") => {
            #[derive(Deserialize)]
            struct Window {
                days: u64,
            }
            let trend = service.trend(now, body::<Window>(input)?.days)?;
            let daily = trend
                .daily
                .into_iter()
                .map(|(date, count)| {
                    let mut row = render(count)?;
                    row["date"] = json!(date);
                    Ok(row)
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(json!({"from":iso(trend.from),"to":iso(now),"daily":daily}))
        }
        (
            "POST",
            "/core/platform/metrics/get"
            | "/core/platform/metrics/overview"
            | "/core/platform/metrics/attention",
        ) => {
            if input != json!({}) {
                return Err(Error::Invalid("Expected empty object"));
            }
            if req.path.ends_with("/attention") {
                return Ok(attention(service.attention()?));
            }
            let values = metrics(service.metrics(now)?, now)?;
            if req.path.ends_with("/overview") {
                Ok(json!({"metrics":values,"attention":attention(service.attention()?)}))
            } else {
                Ok(values)
            }
        }
        _ => Err(Error::Missing),
    }
}

fn changed(row: Changed) -> Result<Value> {
    match row {
        Changed::Retried(_) => Ok(json!({"accepted":true})),
        Changed::School(school, effective) => {
            let mut result = render(school)?;
            result["effective"] = render(effective)?;
            Ok(result)
        }
        Changed::Organization(v) => render(v),
        Changed::Settings(s) => render(s),
        Changed::Operator(op) => render(op),
    }
}

impl PlatformRequest {
    pub fn operation(&self) -> edaya_application::platform::Operation {
        use edaya_application::platform::Operation::*;
        if self.method != "POST" {
            return Other;
        }
        match self.path.as_str() {
            "internal-mail-complete"
            | "internal-ownership"
            | "/core/platform/creation-invitations/issue"
            | "/core/platform/creation-invitations/act" => Invitations,
            "internal-publish-invites" => PublishInvitations,
            "internal-language-copy" => Language,
            "internal-publish-school" => PublishSchool,
            "internal-claim-accept" | "internal-transfer-resume" => Ownership,
            "/core/platform/operations/retry" => Retry,
            path if path.starts_with("/core/platform/schools/") => Schools,
            _ => Other,
        }
    }
}
