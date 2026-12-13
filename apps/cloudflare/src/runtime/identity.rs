use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use edaya_identity::{
    domain::{Fault, REAUTH, STORAGE},
    ports::Store as IdentityPort,
    services::{Call, Config, Output, Service, snapshot},
};
use edaya_school::ports::onboarding::Vault;
use edaya_sqlite::identity::{IdentityStore, SCHEMA};
use serde_json::json;

fn unavailable() -> worker::Error {
    worker::Error::RustError("Identity unavailable".into())
}
fn enabled(env: &Env, k: &str) -> bool {
    env.var(k).is_ok_and(|s| s.to_string() == "true")
}
fn config(env: &Env) -> Result<Config> {
    Ok(Config {
        secret: env.secret("BETTER_AUTH_SECRET")?.to_string(),
        keys: serde_json::from_str(&env.secret("ACCOUNT_SECURITY_KEYS")?.to_string())?,
        version: env.var("ACCOUNT_SECURITY_KEY_VERSION")?.to_string(),
        origin: env.var("EDAYA_PUBLIC_ORIGIN")?.to_string(),
        whatsapp: env
            .var("PHONE_AUTH_MODE")
            .is_ok_and(|s| s.to_string() == "whatsapp_first"),
        privileged_totp: enabled(env, "REQUIRE_PRIVILEGED_TOTP"),
        admin_emails: var(env, "PLATFORM_BOOTSTRAP_EMAILS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
        #[cfg(feature = "local-fixtures")]
        fixture_mfa_subjects: None,
        registration: enabled(env, "ALLOW_PUBLIC_ACCOUNT_REGISTRATION"),
    })
}
#[durable_object]
pub struct Identity {
    state: State,
    env: Env,
    ready: bool,
    verifier: Rc<RefCell<Option<(Value, Jwks)>>>,
}

fn authenticate<S: IdentityPort>(
    svc: &Service<'_, S>,
    raw: &str,
    verifier: &RefCell<Option<(Value, Jwks)>>,
) -> edaya_identity::domain::Result<Output> {
    // Reload the public verifier when the sealed key changes, including
    // after imports or rotations. A bearer cannot predate our signing key.
    let sealed = svc.store.get("key", "signing")?.ok_or(REAUTH)?;
    let mut cached = verifier.borrow_mut();
    if cached.as_ref().is_none_or(|(key, _)| *key != sealed) {
        let keys = serde_json::from_value(svc.jwks()?).map_err(|_| STORAGE)?;
        *cached = Some((sealed, keys));
    }
    let (_, jwks) = cached.as_ref().ok_or(STORAGE)?;
    let origin = &svc.config.origin;
    let p = jwks
        .verify(raw, origin, origin, svc.now / 1000)
        .map_err(|_| REAUTH)?;
    let payload = raw.split('.').nth(1).ok_or(REAUTH)?;
    let claims: Value =
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).map_err(|_| REAUTH)?)
            .map_err(|_| REAUTH)?;
    let active = svc.run(&Call {
        action: "check-session".into(),
        body: claims,
        ..Default::default()
    })?;
    Ok(Output {
        body: json!({"principal":p,"email":active.body["email"]}),
        ..Default::default()
    })
}

impl DurableObject for Identity {
    fn new(state: State, env: Env) -> Self {
        let ready = Driver(state.storage().sql()).execute(SCHEMA, &[]).is_ok();
        Self {
            state,
            env,
            ready,
            verifier: Rc::default(),
        }
    }
    async fn fetch(&self, mut req: Request) -> Result<Response> {
        if !self.ready || self.state.id().name().as_deref() != Some("identity") {
            return reply(Err(Error::Storage));
        }
        let c: Call = req.json().await?;
        let cfg = config(&self.env)?;
        #[cfg(feature = "local-fixtures")]
        let (cfg, offset) = if self.env.service("TEST_TRANSPORT").is_ok() {
            let controls: Value = providers::fixture(&self.env, "controls", &Value::Null)
                .await?
                .json()
                .await?;
            let mut cfg = cfg;
            cfg.fixture_mfa_subjects = Some(serde_json::from_value(controls["subjects"].clone())?);
            cfg.privileged_totp = controls["adminMfa"] == true;
            (cfg, controls["offset"].as_i64().unwrap_or(0))
        } else {
            (cfg, 0)
        };
        #[cfg(not(feature = "local-fixtures"))]
        let offset = 0;
        let migration = var(&self.env, "EDAYA_ACCOUNT_IMPORT")
            .ok()
            .filter(|s| !s.is_empty());
        let db = IdentityStore(Driver(self.state.storage().sql()));
        let progress = db
            .get("progress", snapshot::TARGET)
            .map_err(|_| unavailable())?;
        if let Some(p) = &progress
            && migration.as_deref() != p["root"].as_str()
        {
            return reply(Err(Error::Storage));
        }
        let mut batch = None;
        if let Some(pin) = &migration {
            if cfg.origin != "https://staging.api-rs.edayaplus.com"
                || pin.len() != 64
                || !pin.bytes().all(|c| c.is_ascii_hexdigit())
            {
                return reply(Err(Error::Storage));
            }

            if db
                .get("snapshot", snapshot::TARGET)
                .map_err(|_| unavailable())?
                .as_ref()
                != Some(&json!(pin))
            {
                if c.action != "maintenance"
                    || (progress.is_none() && !db.empty().map_err(|_| unavailable())?)
                {
                    return reply(Err(Error::Storage));
                }
                let expected = progress
                    .as_ref()
                    .and_then(|p| p["next"].as_str())
                    .unwrap_or(pin.as_str());
                let obj = self
                    .env
                    .bucket("FILES")?
                    .get(format!("rust/migration/{expected}.sealed"))
                    .execute()
                    .await?
                    .ok_or_else(unavailable)?;
                if obj.size() > snapshot::LIMIT as u64 {
                    return reply(Err(Error::Storage));
                }
                batch = Some(
                    snapshot::read(
                        &cfg,
                        &obj.body().ok_or_else(unavailable)?.text().await?,
                        expected,
                    )
                    .map_err(|_| unavailable())?,
                );
            }
        }
        let verifier = self.verifier.clone();
        transact(&self.state, move |db| {
            let store = IdentityStore(db);
            let svc = Service {
                config: &cfg,
                store: &store,
                now: now().timestamp_millis() + offset,
            };
            if let (Some(data), Some(pin)) = (batch, migration) {
                svc.import(&data, &pin, store.empty().map_err(|_| Error::Storage)?)
                    .map_err(|_| Error::Storage)?;
            }
            if store
                .get("progress", snapshot::TARGET)
                .map_err(|_| Error::Storage)?
                .is_some()
            {
                return Ok(json!({"ok":Output{body:json!([]),..Default::default()}}));
            }
            let result = match c.action.as_str() {
                "maintenance" => store.clean(svc.now).map(|items| Output {
                    body: json!(items),
                    ..Default::default()
                }),
                "authenticate" => authenticate(&svc, &c.credential, &verifier),
                _ => svc.run(&c),
            };
            match result {
                Ok(output) => Ok(json!({"ok":output})),
                Err(STORAGE) => Err(Error::Storage),
                Err(Fault(status, code)) => Ok(json!({"status":status,"error":code})),
            }
        })
        .await
    }
}
type Answer<T> = std::result::Result<T, Fault>;
fn command(action: &str, body: Value) -> Call {
    Call {
        action: action.into(),
        body,
        ..Default::default()
    }
}
pub(super) async fn call(env: &Env, c: &Call) -> Answer<Output> {
    let stub = env
        .durable_object("IDENTITY_DB")
        .and_then(|n| n.get_by_name("identity"))
        .map_err(|_| STORAGE)?;
    let mut res = internal(stub, serde_json::to_string(c).map_err(|_| STORAGE)?)
        .await
        .map_err(|_| STORAGE)?;
    if res.status_code() != 200 {
        return Err(STORAGE);
    }
    let mut v = res.json::<Value>().await.map_err(|_| STORAGE)?;
    if let Some(code) = v["error"].as_str() {
        // Only return failure names defined by our own private actor.
        let code = edaya_identity::domain::error_code(code).ok_or(STORAGE)?;
        return Err(Fault(v["status"].as_u64().unwrap_or(503) as u16, code));
    }
    serde_json::from_value(v["ok"].take()).map_err(|_| STORAGE)
}
async fn platform(env: &Env, path: &str, body: Value) -> Answer<Value> {
    let mut res = invitation::submit(env, path, body)
        .await
        .map_err(|_| STORAGE)?;
    res.json().await.map_err(|_| STORAGE)
}
async fn teacher(env: &Env, scope: &Value, id: &Value) -> Answer<()> {
    if scope.is_null() {
        return Ok(());
    }
    let school: SchoolId = serde_json::from_value(scope["schoolId"].clone()).map_err(|_| REAUTH)?;
    let principal = domain::Principal {
        subject: serde_json::from_value(id.clone()).map_err(|_| REAUTH)?,
        assurance: domain::Assurance::Verified,
        teacher_scope: None,
    };
    let lookup = PlatformRequest {
        path: "internal-school-policy".into(),
        method: "GET".into(),
        body: json!(school),
        principal: principal.clone(),
    };
    let mut res = internal(
        env.durable_object("PLATFORM")
            .and_then(|n| n.get_by_name("platform"))
            .map_err(|_| STORAGE)?,
        json!(lookup).to_string(),
    )
    .await
    .map_err(|_| STORAGE)?;
    if res.status_code() != 200 {
        return Err(REAUTH);
    }
    let stub = env
        .durable_object("SCHOOLS")
        .and_then(|n| n.get_by_name(school.as_str()))
        .map_err(|_| STORAGE)?;
    let req = SchoolRequest {
        school,
        policy: Some(res.json().await.map_err(|_| STORAGE)?),
        principal,
        method: "GET".into(),
        path: "internal-teacher-eligible".into(),
        body: scope.clone(),
        actor: None,
        kind: None,
        year: None,
    };
    let mut result = internal(stub, json!(req).to_string())
        .await
        .map_err(|_| STORAGE)?;
    if result.status_code() != 200 || !result.json::<bool>().await.unwrap_or(false) {
        return Err(REAUTH);
    }
    Ok(())
}
pub(super) async fn principal(env: &Env, raw: String) -> domain::Result<domain::Principal> {
    let r = call(
        env,
        &Call {
            action: "authenticate".into(),
            credential: raw,
            ..Default::default()
        },
    )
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
        teacher(env, &json!(scope), &json!(p.subject))
            .await
            .map_err(|_| Error::Unauthorized)?;
    } else if r.body["email"].is_string()
        && (!enabled(env, "REQUIRE_PRIVILEGED_TOTP") || p.assurance == domain::Assurance::Strong)
    {
        platform(
            env,
            "internal-bootstrap-verified",
            json!({"subjectId":p.subject,"email":r.body["email"]}),
        )
        .await
        .map_err(|_| Error::Storage)?;
    }
    Ok(p)
}
async fn project(env: &Env, event: Value) -> Answer<()> {
    let path = if event["id"].is_string() {
        "internal-project-revocation"
    } else {
        "internal-language-copy"
    };
    let subject = if event["id"].is_string() {
        &event["actorId"]
    } else {
        &event["accountId"]
    };
    let req = PlatformRequest {
        method: "POST".into(),
        path: path.into(),
        principal: domain::Principal {
            subject: serde_json::from_value(subject.clone()).map_err(|_| STORAGE)?,
            assurance: domain::Assurance::Verified,
            teacher_scope: None,
        },
        body: event.clone(),
    };
    let stub = env
        .durable_object("PLATFORM")
        .and_then(|n| n.get_by_name("platform"))
        .map_err(|_| STORAGE)?;
    if internal(stub, json!(req).to_string())
        .await
        .map_err(|_| STORAGE)?
        .status_code()
        != 200
    {
        return Err(STORAGE);
    }
    call(env, &command("ack", event)).await?;
    Ok(())
}
pub(super) async fn maintain(env: &Env) -> Result<()> {
    let work = call(env, &command("maintenance", Value::Null))
        .await
        .map_err(|_| unavailable())?;
    for item in work.body.as_array().ok_or_else(unavailable)? {
        project(env, item.clone())
            .await
            .map_err(|_| unavailable())?;
    }
    Ok(())
}
async fn execute(env: &Env, c: &Call) -> Answer<Output> {
    let mut out = call(env, c).await?;
    if let Some(delivery) = out.delivery.take() {
        let status = providers::code(env, &delivery).await.unwrap_or("uncertain");
        let action = if delivery["purpose"] == "teacher" {
            "quick-delivered"
        } else {
            "delivery"
        };
        out = call(
            env,
            &Call {
                credential: c.credential.clone(),
                ..command(
                    action,
                    json!({"challenge":delivery["challenge"],"status":status}),
                )
            },
        )
        .await?;
    }
    if let Some(e) = out.projection.take()
        && project(env, e).await.is_ok()
        && c.action == "revoke"
    {
        out.body["auditProjectionPending"] = json!(false)
    }
    Ok(out)
}
pub(super) async fn private(env: &Env, path: &str, b: Value) -> Result<Response> {
    if path == "contact-code" {
        let status = providers::code(env, &b).await?;
        return Ok(Response::empty()?.with_status(if status == "accepted" { 204 } else { 503 }));
    }
    match execute(env, &command(path, b)).await {
        Ok(v) => Response::from_json(&v.body),
        Err(Fault(s, code)) => Ok(Response::from_json(
            &json!({"code":code,"message":code.replace('_'," ")}),
        )?
        .with_status(s)),
    }
}
const INVALID: Fault = Fault(400, "invalid_request");
const MISSING: Fault = Fault(404, "not_found");
const BAD_CLAIM: Fault = Fault(400, "invalid_invitation");
const POST: &[&str] = &[
    "otp/start",
    "otp/status",
    "otp/resend",
    "otp/verify",
    "registration/complete",
    "teacher-code",
    "identifiers/start",
    "identifiers/unlink",
    "identifiers/messaging-primary",
    "security",
    "totp/confirm",
    "totp/verify",
    "totp/enroll",
    "totp/disable",
    "recovery",
    "session",
    "access-token",
    "sign-out",
    "sign-out-all",
    "notification-language",
    "notification-language/select",
];
fn cookie_name(secure: bool, browser_origin: Option<&str>) -> String {
    let base = if secure {
        "__Host-edaya_session"
    } else {
        "edaya_session"
    };
    // Both apps send all API cookies. Never fall back to an old shared session.
    match browser_origin {
        Some(origin) => format!("{base}_{}", URL_SAFE_NO_PAD.encode(origin)),
        None => base.into(),
    }
}
fn credential(req: &Request, cookie: &str) -> String {
    if let Some(raw) = header(req, "Authorization")
        && let Some(value) = raw.strip_prefix("Bearer ")
        && value
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"_-".contains(&v))
    {
        return value.into();
    }
    header(req, "Cookie")
        .unwrap_or_default()
        .split(';')
        .filter_map(|s| s.trim().split_once('='))
        .find(|(k, _)| *k == cookie)
        .map(|(_, v)| v.to_owned())
        .unwrap_or_default()
}
async fn json_body(req: &mut Request) -> Answer<Value> {
    if header(req, "Content-Type").is_none_or(|s| s.split(';').next() != Some("application/json")) {
        return Err(Fault(415, "json_required"));
    }
    let mut chunks = req.stream().map_err(|_| INVALID)?;
    let mut data = Vec::new();
    while let Some(chunk) = chunks.next().await {
        let bytes = chunk.map_err(|_| INVALID)?;
        if data.len() + bytes.len() > 16384 {
            return Err(INVALID);
        }
        data.extend_from_slice(&bytes);
    }
    let body: Value = serde_json::from_slice(&data).map_err(|_| INVALID)?;
    if !body.is_object() {
        return Err(INVALID);
    }
    Ok(body)
}
async fn claims(env: &Env, mut c: Call, review: bool) -> Answer<Output> {
    if review {
        c.action = "claim-limit".into();
        call(env, &c).await?;
        let secret = env
            .secret("EDAYA_INVITATION_SECRET")
            .map_err(|_| STORAGE)?
            .to_string();
        let token = c.body["token"]
            .as_str()
            .map(str::trim)
            .filter(|v| (16..=256).contains(&v.len()))
            .ok_or(BAD_CLAIM)?;
        let digest = edaya_http::invitation::Security(Some(&secret))
            .digest(token)
            .map_err(|_| BAD_CLAIM)?;
        c.body = json!({"review":platform(env,"internal-claim-review",json!(digest)).await?});
        c.action = "claim-review".into();
        return call(env, &c).await;
    }
    c.action = "claim-id".into();
    let id = call(env, &c).await?.body;
    let row = platform(env, "internal-claim-contact", id.clone()).await?;
    if row.is_null() {
        return Err(BAD_CLAIM);
    }
    if c.credential.is_empty() {
        c.terms = terms::accepted(env, &c.body).await?
    }
    c.body["review"] = row.clone();
    c.action = "claim-prepare".into();
    let prepared = call(env, &c).await?;
    if prepared.body["state"] == "enrollment_required" {
        return Ok(prepared);
    }
    let subject = &prepared.body["subjectId"];
    platform(env,"internal-claim-accept",json!({"id":id,"requestId":c.body["requestId"],"subjectId":subject,"version":row["version"]})).await?;
    c.action = "claim-finish".into();
    c.body["accepted"] = subject.clone();
    call(env, &c).await
}
async fn public(env: &Env, mut req: Request, allowed: bool, cookie: &str) -> Answer<Output> {
    let path = req.path();
    let action = path.strip_prefix("/auth/edaya/").unwrap_or_default();
    let claim = matches!(
        path.as_str(),
        "/public/invitation-claims/verify" | "/public/invitation-claims/complete"
    );
    if req.method() == Method::Get {
        if path == "/.well-known/jwks.json" || action == ".well-known/jwks.json" {
            return call(env, &command("jwks", Value::Null)).await;
        }
        if action == "terms" {
            let locale = req
                .url()
                .map_err(|_| INVALID)?
                .query_pairs()
                .find(|(k, _)| k == "locale")
                .map(|(_, v)| v.into_owned())
                .unwrap_or("fr".into());
            return Ok(Output {
                body: terms::current(env, &locale).await?,
                ..Default::default()
            });
        }
        if action != "methods" {
            return Err(MISSING);
        }
        let wa = env
            .var("PHONE_AUTH_MODE")
            .is_ok_and(|s| s.to_string() == "whatsapp_first");
        let available = platform(env, "internal-teacher-codes", Value::Null).await?;
        let mut phone = json!({"key":"phone_otp","kind":"phone","available":wa,"channels":[],"countries":[],"prefixes":[],"methodPrefixes":{}});
        if wa {
            phone["defaultChannel"] = json!("whatsapp");
            phone["channels"] = json!(["whatsapp"]);
            phone["countries"] = json!(["CI"]);
            phone["prefixes"] = json!(["+22501", "+22505", "+22507"]);
            phone["methodPrefixes"] = json!({"whatsapp":phone["prefixes"]});
            #[cfg(feature = "local-fixtures")]
            if env.service("TEST_TRANSPORT").is_ok() {
                phone["channels"] = json!(["whatsapp", "sms"]);
                phone["methodPrefixes"]["sms"] = phone["prefixes"].clone();
            }
        }
        return Ok(Output {
            body: json!({"publicAccountRegistration":enabled(env,"ALLOW_PUBLIC_ACCOUNT_REGISTRATION"),"teacherCodesAvailable":available,"methods":[{"kind":"email","key":"email_otp","available":true,"channels":["email"]},phone]}),
            ..Default::default()
        });
    }
    if req.method() != Method::Post || (!claim && !POST.contains(&action)) {
        return Err(MISSING);
    }
    if let Some(origin) = header(&req, "Origin") {
        if !allowed && var(env, "EDAYA_PUBLIC_ORIGIN").ok().as_ref() != Some(&origin) {
            return Err(Fault(403, "untrusted_origin"));
        }
    } else if header(&req, "Cookie").is_some() {
        return Err(Fault(403, "origin_required"));
    }
    let mut c = Call {
        action: action.into(),
        credential: credential(&req, cookie),
        ip: header(&req, "CF-Connecting-IP").unwrap_or_else(|| "unknown".into()),
        body: json_body(&mut req).await?,
        ..Default::default()
    };
    let permitted: &[&str] = match action {
        "otp/start" | "identifiers/start" => &[
            "kind",
            "value",
            "channel",
            "locale",
            "requestId",
            "recoveryEligible",
            "termsAcceptance",
        ],
        "otp/resend" => &["challenge", "requestId", "action"],
        "otp/status" | "totp/enroll" => &["challenge"],
        "otp/verify" | "totp/verify" | "totp/confirm" | "recovery" => &["challenge", "code"],
        "registration/complete" => &["challenge", "proof", "termsAcceptance"],
        "teacher-code" => &["code", "termsAcceptance"],
        "identifiers/unlink" | "identifiers/messaging-primary" => &["identifierId"],
        "access-token" => &["resource"],
        "notification-language/select" => &["locale"],
        _ if path == "/public/invitation-claims/verify" => &["token"],
        _ if path == "/public/invitation-claims/complete" => {
            &["claim", "authenticatorCode", "termsAcceptance", "requestId"]
        }
        _ => &[],
    };
    for (name, value) in c.body.as_object().ok_or(INVALID)? {
        if !permitted.contains(&name.as_str()) {
            return Err(INVALID);
        }
        let valid = match name.as_str() {
            "locale" => {
                value == "fr"
                    || value == "en"
                    || (value.is_null() && action == "notification-language/select")
            }
            "recoveryEligible" => value.is_boolean(),
            "termsAcceptance" => {
                value.as_object().is_some_and(|v| v.len() == 3)
                    && value["accepted"] == true
                    && matches!(value["locale"].as_str(), Some("fr" | "en"))
                    && value["version"]
                        .as_str()
                        .is_some_and(|v| !v.is_empty() && v.len() <= 128)
            }
            "authenticatorCode" => value
                .as_str()
                .is_some_and(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_digit())),
            "challenge" | "code" | "proof" => value
                .as_str()
                .is_some_and(|v| !v.is_empty() && v.len() <= 128),
            _ => value
                .as_str()
                .is_some_and(|v| !v.is_empty() && v.len() <= 2048),
        };
        if !valid {
            return Err(INVALID);
        }
    }
    if let Some(id) = c.body.get("requestId")
        && id.as_str().is_none_or(|v| {
            v.len() != 36
                || !v.bytes().enumerate().all(|(n, b)| {
                    if matches!(n, 8 | 13 | 18 | 23) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
        })
    {
        return Err(INVALID);
    }
    if claim {
        let verify = path.ends_with("/verify");
        if !verify && c.body["requestId"].is_null() {
            return Err(INVALID);
        }
        return claims(env, c, verify).await;
    }
    if matches!(
        action,
        "otp/start" | "teacher-code" | "registration/complete"
    ) {
        c.terms = terms::accepted(env, &c.body).await?
    }
    let check_policy = enabled(env, "REQUIRE_PRIVILEGED_TOTP");
    let mut subject = Value::Null;
    if action == "teacher-code" {
        c.action = "teacher-lookup".into();
        let target = call(env, &c).await?.body;
        subject = target["accountId"].clone();
        teacher(env, &target, &subject).await?;
        c.teacher_eligible = true;
        c.body["checkedTarget"] = target;
    } else if matches!(
        action,
        "session"
            | "access-token"
            | "security"
            | "totp/disable"
            | "notification-language"
            | "notification-language/select"
    ) {
        c.action = "context".into();
        let ctx = call(env, &c).await?.body;
        subject = ctx["subject"].clone();
        teacher(env, &ctx["scope"], &subject).await?;
    } else if check_policy && matches!(action, "otp/verify" | "registration/complete") {
        c.action = "resolve-policy".into();
        subject = call(env, &c).await?.body;
    }
    if check_policy && subject.is_string() {
        let p = domain::Principal {
            subject: serde_json::from_value(subject).map_err(|_| STORAGE)?,
            assurance: domain::Assurance::Verified,
            teacher_scope: None,
        };
        c.requires_totp = accounts::privileged(env, &p).await.map_err(|_| STORAGE)?;
    }
    c.action = action.into();
    execute(env, &c).await
}
pub(super) async fn http(
    env: &Env,
    req: Request,
    trusted_origin: Option<&str>,
) -> Result<Response> {
    let native = header(&req, "X-EDaya-Client").as_deref() == Some("native");
    let api = env.var("EDAYA_PUBLIC_ORIGIN")?.to_string();
    let secure = api.starts_with("https://");
    let name = cookie_name(secure, trusted_origin.filter(|&origin| origin != api));
    let mut res = match public(env, req, trusted_origin.is_some(), &name).await {
        Ok(mut out) => {
            let mut cookie = None;
            if let Some(key) = out.credential {
                let age = if key.is_empty() { 0 } else { 604800 };
                if native && age > 0 {
                    out.body["token"] = json!(key)
                }
                cookie = Some(format!(
                    "{name}={key}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{}",
                    if secure { "; Secure" } else { "" }
                ));
            }
            let mut res = Response::from_json(&out.body)?;
            if let Some(cookie) = cookie {
                res.headers_mut().set("Set-Cookie", &cookie)?
            }
            res
        }
        Err(Fault(status, code)) => {
            Response::from_json(&json!({"code":code,"message":code.replace('_'," ")}))?
                .with_status(status)
        }
    };
    res.headers_mut().set("Cache-Control", "no-store")?;
    Ok(res)
}
