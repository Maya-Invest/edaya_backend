//! Session checks and proof delivery across Account, School and Platform.
//! The identity core's Call and Output never carry Worker requests or responses.
use edaya_identity::{
    domain::{FailureKind, Fault, Result as Answer, STORAGE},
    services::{Call, Output},
};
use edaya_school::domain::{self, Error};
use serde_json::{Value, json};

pub mod social;

pub const BAD_CLAIM: Fault = Fault(FailureKind::Invalid, "invalid_invitation");
pub trait AccountAccess {
    async fn call(&self, c: &Call) -> Answer<Output>;
    async fn project(&self, event: &Value) -> Answer<()>;
    async fn deliver(&self, delivery: &Value) -> Answer<&'static str>;
}
pub trait AccessPolicy: AccountAccess {
    fn require_strong(&self) -> bool;
    async fn teacher(&self, scope: &Value, subject: &Value) -> Answer<()>;
    async fn bootstrap(&self, p: &domain::Principal, email: &Value) -> Answer<()>;
    async fn privileged(&self, p: &domain::Principal) -> Answer<bool>;
    async fn terms(&self, input: &Value) -> Answer<Value>;
}
pub trait InvitationAccess: AccessPolicy {
    fn digest(&self, token: &str) -> Answer<String>;
    async fn review(&self, digest: String) -> Answer<Value>;
    async fn contact(&self, id: &Value) -> Answer<Value>;
    async fn accept(
        &self,
        id: &Value,
        request: &Value,
        subject: &Value,
        version: &Value,
    ) -> Answer<()>;
}
fn command(action: &str, body: Value) -> Call {
    Call {
        action: action.into(),
        body,
        ..Default::default()
    }
}
pub async fn principal(
    host: &impl AccessPolicy,
    raw: String,
    local_teacher: bool,
) -> domain::Result<domain::Principal> {
    let r = host
        .call(&Call {
            action: "authenticate".into(),
            credential: raw,
            ..Default::default()
        })
        .await
        .map_err(|e| {
            if e == STORAGE {
                Error::Storage
            } else {
                Error::Unauthorized
            }
        })?;
    let p: domain::Principal =
        serde_json::from_value(r.body["principal"].clone()).map_err(|_| Error::Unauthorized)?;
    if let Some(scope) = &p.teacher_scope {
        if local_teacher {
            return Ok(p);
        }
        host.teacher(&json!(scope), &json!(p.subject))
            .await
            .map_err(|_| Error::Unauthorized)?;
    } else if r.body["email"].is_string()
        && (!host.require_strong() || p.assurance == domain::Assurance::Strong)
    {
        host.bootstrap(&p, &r.body["email"])
            .await
            .map_err(|_| Error::Storage)?;
    }
    Ok(p)
}
async fn project(host: &impl AccountAccess, event: Value) -> Answer<()> {
    host.project(&event).await?;
    host.call(&command("ack", event)).await?;
    Ok(())
}
pub async fn maintain(host: &impl AccountAccess) -> Answer<()> {
    let work = host.call(&command("maintenance", Value::Null)).await?;
    for item in work.body.as_array().ok_or(STORAGE)? {
        project(host, item.clone()).await?;
    }
    Ok(())
}
pub async fn execute(host: &impl AccountAccess, c: &Call) -> Answer<Output> {
    let mut out = host.call(c).await?;
    if let Some(delivery) = out.delivery.take() {
        let status = host.deliver(&delivery).await.unwrap_or("uncertain");
        let action = if delivery["purpose"] == "teacher" {
            "quick-delivered"
        } else {
            "delivery"
        };
        out = host
            .call(&Call {
                credential: c.credential.clone(),
                ..command(
                    action,
                    json!({"challenge":delivery["challenge"],"status":status}),
                )
            })
            .await?;
    }
    if let Some(e) = out.projection.take()
        && project(host, e).await.is_ok()
        && c.action == "revoke"
    {
        out.body["auditProjectionPending"] = json!(false)
    }
    Ok(out)
}
pub async fn claims(host: &impl InvitationAccess, mut c: Call, review: bool) -> Answer<Output> {
    if review {
        c.action = "claim-limit".into();
        host.call(&c).await?;

        let token = c.body["token"]
            .as_str()
            .map(str::trim)
            .filter(|v| (16..=256).contains(&v.len()))
            .ok_or(BAD_CLAIM)?;
        let digest = host.digest(token)?;
        c.body = json!({"review":host.review(digest).await?});
        c.action = "claim-review".into();
        return host.call(&c).await;
    }
    c.action = "claim-id".into();
    let id = host.call(&c).await?.body;
    let row = host.contact(&id).await?;
    if row.is_null() {
        return Err(BAD_CLAIM);
    }
    if c.credential.is_empty() {
        c.terms = host.terms(&c.body).await?
    }
    c.body["review"] = row.clone();
    c.action = "claim-prepare".into();
    let prepared = host.call(&c).await?;
    if prepared.body["state"] == "enrollment_required" {
        return Ok(prepared);
    }
    let subject = &prepared.body["subjectId"];
    host.accept(&id, &c.body["requestId"], subject, &row["version"])
        .await?;
    c.action = "claim-finish".into();
    c.body["accepted"] = subject.clone();
    host.call(&c).await
}
pub async fn authenticate(host: &impl AccessPolicy, action: &str, mut c: Call) -> Answer<Output> {
    if matches!(
        action,
        "otp/start" | "teacher-code" | "registration/complete"
    ) {
        c.terms = host.terms(&c.body).await?
    }
    let check_policy = host.require_strong();
    let mut subject = Value::Null;
    if action == "teacher-code" {
        c.action = "teacher-lookup".into();
        let target = host.call(&c).await?.body;
        subject = target["accountId"].clone();
        host.teacher(&target, &subject).await?;
        c.teacher_eligible = true;
        c.body["checkedTarget"] = target;
    } else if (check_policy && matches!(action, "session" | "access-token"))
        || matches!(
            action,
            "security" | "totp/disable" | "notification-language" | "notification-language/select"
        )
    {
        c.action = "context".into();
        let ctx = host.call(&c).await?.body;
        subject = ctx["subject"].clone();
        host.teacher(&ctx["scope"], &subject).await?;
    } else if check_policy && matches!(action, "otp/verify" | "registration/complete") {
        c.action = "resolve-policy".into();
        subject = host.call(&c).await?.body;
    }
    if check_policy && subject.is_string() {
        let p = domain::Principal {
            subject: serde_json::from_value(subject).map_err(|_| STORAGE)?,
            assurance: domain::Assurance::Verified,
            teacher_scope: None,
        };
        c.requires_totp = host.privileged(&p).await?;
    }
    c.action = action.into();
    execute(host, &c).await
}
pub fn accepted(a: &Value, doc: &Value) -> Answer<Value> {
    if doc["enforced"] == false {
        return Ok(Value::Null);
    }
    let d = &doc["document"];
    if a["accepted"] != true || a["locale"] != d["locale"] || a["version"] != d["version"] {
        return Err(Fault(
            edaya_identity::domain::FailureKind::Invalid,
            "terms_acceptance_required",
        ));
    }
    Ok(json!({"version":d["version"],"locale":d["locale"],"documentHash":d["documentHash"]}))
}

pub struct SignInMethods {
    pub whatsapp: bool,
    pub sms: bool,
    pub registration: bool,
}
pub async fn methods(
    options: SignInMethods,
    teachers: impl AsyncFnOnce() -> Answer<bool>,
) -> Answer<Output> {
    let available = teachers().await?;
    let mut phone = json!({"key":"phone_otp","kind":"phone","available":options.whatsapp,"channels":[],"countries":[],"prefixes":[],"methodPrefixes":{}});
    if options.whatsapp {
        phone["defaultChannel"] = json!("whatsapp");
        phone["channels"] = json!(["whatsapp"]);
        phone["countries"] = json!(["CI"]);
        phone["prefixes"] = json!(edaya_identity::domain::PHONE_PREFIXES);
        phone["methodPrefixes"] = json!({"whatsapp":phone["prefixes"]});
        if options.sms {
            phone["channels"] = json!(["whatsapp", "sms"]);
            phone["methodPrefixes"]["sms"] = phone["prefixes"].clone();
        }
    }
    Ok(Output {
        body: json!({"publicAccountRegistration":options.registration,"teacherCodesAvailable":available,"methods":[{"kind":"email","key":"email_otp","available":true,"channels":["email"]},phone]}),
        ..Default::default()
    })
}

pub fn verified_session(principal: &domain::Principal, live: &Value) -> Answer<Output> {
    if live.is_null() || live["scope"] != json!(principal.teacher_scope) {
        return Err(edaya_identity::domain::REAUTH);
    }
    Ok(Output {
        body: json!({"principal":principal,"email":live["email"]}),
        ..Default::default()
    })
}

/// A teacher-code session may be revoked while the school is consulted.
/// Reread the live account before issuing a credential for that scope.
pub async fn renewal<E: From<Fault>>(
    request: &Call,
    checked_teacher: bool,
    mut read: impl AsyncFnMut() -> Result<Value, E>,
    check: impl AsyncFnOnce(&Value) -> Result<(), E>,
) -> Result<(Value, Call), E> {
    let mut rows = read().await?;
    if !checked_teacher && !rows["session"]["teacherScope"].is_null() {
        let scope = rows["session"]["teacherScope"].clone();
        check(&scope).await?;
        rows = read().await?;
        if rows["session"]["teacherScope"] != scope {
            return Err(edaya_identity::domain::REAUTH.into());
        }
    }
    if rows.is_null() {
        return Err(edaya_identity::domain::REAUTH.into());
    }
    let requires_totp = request.requires_totp || rows["totp"].as_bool().ok_or(STORAGE)?;
    Ok((
        rows,
        Call {
            action: request.action.clone(),
            credential: request.credential.clone(),
            body: request.body.clone(),
            requires_totp,
            ..Default::default()
        },
    ))
}

pub fn session_rows(
    store: &impl edaya_identity::ports::Store,
    id: &str,
    digest: &str,
) -> domain::Result<Value> {
    let load = |kind, key| store.get(kind, key).map_err(|_| Error::Storage);
    let Some(session) = load("session", digest)? else {
        return Ok(Value::Null);
    };
    if session["accountId"] != id {
        return Err(Error::Forbidden);
    }
    let account = load("account", id)?;
    let security = load("security", id)?;
    Ok(
        json!({"session":session,"account":account,"totp":security.is_some_and(|v|v["secret"].is_string())}),
    )
}

/// Only acknowledge an event that was published. An unavailable destination
/// leaves the event for the next alarm without blocking unrelated accounts.
pub async fn flush<E>(
    events: Vec<Value>,
    mut publish: impl AsyncFnMut(&Value) -> Result<(), Fault>,
    mut acknowledge: impl AsyncFnMut(Value) -> Result<(), E>,
) -> Result<(), E> {
    for event in events {
        if publish(&event).await.is_ok() {
            acknowledge(event).await?;
        }
    }
    Ok(())
}
