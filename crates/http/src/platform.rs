use super::*;
use edaya_application::platform::{Administration, Attention, Metrics, Platform};
use edaya_domain::platform::{Change, Changed, OperatorCommand, SettingsCommand};
use edaya_domain::platform::{DirectoryQuery, OrganizationFilter, OrganizationQuery};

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

fn bounded(value: &Value) -> Result<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
        .map(String::from)
        .ok_or(Error::Invalid("Invalid identifier"))
}
fn page(input: &Value, extra: &[&str]) -> Result<(u32, u32, Option<String>)> {
    let invalid = Error::Invalid("Invalid directory query");
    let rows = input.as_object().ok_or(invalid.clone())?;
    if rows.keys().any(|k| {
        !matches!(k.as_str(), "offset" | "limit" | "search") && !extra.contains(&k.as_str())
    }) {
        return Err(invalid);
    }
    let limit = input
        .get("limit")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(25);
    let offset = input
        .get("offset")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(0);
    let search = input
        .get("search")
        .map(|v| {
            v.as_str()
                .map(|s| s.trim().to_owned())
                .ok_or(invalid.clone())
        })
        .transpose()?;
    if !(1..=100).contains(&limit)
        || search
            .as_ref()
            .is_some_and(|s| s.encode_utf16().count() > 200)
    {
        return Err(invalid);
    }
    Ok((limit, offset, search))
}
fn directory(input: Value, lookup: bool) -> Result<DirectoryQuery> {
    let (limit, offset, search) = page(
        &input,
        if lookup {
            &["id"]
        } else {
            &["active", "organizationId"]
        },
    )?;
    let organization = match input.get("organizationId") {
        None => OrganizationFilter::Any,
        Some(Value::Null) => OrganizationFilter::Unassigned,
        Some(value) => OrganizationFilter::Assigned(bounded(value)?),
    };
    let active = input.get("active").cloned().map(body).transpose()?;
    let id = input
        .get("id")
        .map(|v| SchoolId::new(&bounded(v)?))
        .transpose()?;
    Ok(DirectoryQuery {
        limit,
        offset,
        search,
        organization,
        active,
        id,
    })
}
fn organizations(input: Value) -> Result<OrganizationQuery> {
    let (limit, offset, search) = page(&input, &["ids"])?;
    let ids = input
        .get("ids")
        .map(|v| {
            v.as_array()
                .filter(|items| (1..=100).contains(&items.len()))
                .ok_or(Error::Invalid("Invalid organization IDs"))?
                .iter()
                .map(bounded)
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?;
    Ok(OrganizationQuery {
        limit,
        offset,
        search,
        ids,
    })
}

fn valid_platform_permissions(input: &[String]) -> Result<()> {
    let catalog = permissions()?;
    let actions = catalog["items"].as_array().ok_or(Error::Storage)?;
    if input.iter().any(|p| {
        p == "PLATFORM_REGISTER_SCHOOL"
            || !actions
                .iter()
                .any(|v| v["permission"] == *p && v["scopePolicy"]["mode"] == "platform")
    }) {
        return Err(Error::Invalid("Invalid platform permission"));
    }
    Ok(())
}
pub fn dispatch(repo: &impl Administration, req: PlatformRequest, now: Instant) -> Result<Value> {
    if req.method == "POST" {
        if let Some(path) = req.path.strip_prefix("/core/platform/support/")
            && !path.contains('/')
            && path != "finish"
        {
            return super::support::handle(repo, &req.principal, None, path, req.body, now);
        }
        if req.path == "internal-finish-support" {
            return super::support::handle(repo, &req.principal, None, "finish", req.body, now);
        }
        if req.path == "internal-school-preferences" {
            let (manager, path, input): (_, String, Value) = body(req.body)?;
            let change = match path.as_str() {
                "get" if input == json!({}) => None,
                "get" => return Err(Error::Invalid("Unexpected school preference fields")),
                "update"
                    if input["preferences"]
                        .get("notifications")
                        .is_some_and(Value::is_null) =>
                {
                    return Err(Error::Invalid("Expected notification channels"));
                }
                "update" => Some(body(input)?),
                _ => return Err(Error::Missing),
            };
            return render(edaya_application::platform::preferences(
                repo,
                &req.principal,
                manager,
                change,
                now,
            )?);
        }
        if req.path == "internal-school-support" {
            let (manager, path, input): (_, String, _) = body(req.body)?;
            return super::support::handle(repo, &req.principal, Some(manager), &path, input, now);
        }
    }
    let service = Platform::open(repo, &req.principal)?;
    let user = service.me();
    let input = req.body;
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/core/platform/notification-deliveries/list") => {
            super::delivery::page(service.notification_list(body(input)?, now)?)
        }
        ("POST", "/core/platform/notification-deliveries/inspect") => {
            super::delivery::inspect(service.notification_detail(body(input)?, now)?)
        }
        ("POST", path) if path.starts_with("/core/platform/integrations/") => {
            super::integration::handle(
                &service,
                path.trim_start_matches("/core/platform/integrations/"),
                input,
                now,
            )
        }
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
            let q: edaya_domain::accounts::CreateOperator = body(input)?;
            valid_platform_permissions(&q.permissions)?;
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
            valid_platform_permissions(&update.permissions)?;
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
            if !uuid_format(&q.request_id) || q.revision == 0 {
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
pub(super) fn uuid_format(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
/// Record only trusted handler names, never the request payload or exception text.
pub fn audit_action(req: &PlatformRequest) -> Option<&'static str> {
    if req.method != "POST" {
        return None;
    }
    Some(match req.path.strip_prefix("/core/platform/")? {
        "integrations/list" => "administration.listIntegrations",
        "integrations/create" => "administration.createIntegration",
        "integrations/update" => "administration.updateIntegration",
        "integrations/rotate" => "administration.rotateIntegration",
        "integrations/revoke" => "administration.revokeIntegration",
        "creation-invitations/list" => "administration.listCreationInvitations",
        "creation-invitations/issue" => "administration.issueCreationInvitation",
        "creation-invitations/act" => "administration.actCreationInvitation",
        "support/list" => "administration.listSupportCases",
        "support/create" => "administration.createSupportCase",
        "support/update" => "administration.updateSupportCase",
        "support/reply" => "administration.replySupportCase",
        "support/grants" => "administration.listSupportGrants",
        "support/request-access" => "administration.requestSupportGrant",
        "support/decide-access" => "administration.decideSupportGrant",
        "support/read" => "administration.readSupport",
        "accounts/inspect" => "administration.inspectAccount",
        "accounts/revoke-sessions" => "administration.revokeAccountSessions",
        "activity/list" => "administration.listActivity",
        "operations/list" => "administration.listOperations",
        "operations/retry" => "administration.retryOperation",
        "operators/update" => "administration.updateOperator",
        "settings/get" => "administration.getSettings",
        "settings/update" => "administration.updateSettings",
        "schools/with-organizations" => "administration.listSchoolsWithOrganizations",
        "schools/list" => "administration.listSchools",
        "schools/update" => "administration.updateSchool",
        "organizations/list" => "administration.listOrganizations",
        "organizations/save" => "administration.saveOrganization",
        "metrics/get" => "administration.getMetrics",
        "metrics/overview" => "administration.getPlatformOverview",
        "metrics/attention" => "administration.getAttention",
        "metrics/deliveries" => "administration.getDeliveryTrend",
        _ => return None,
    })
}
