use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use edaya_identity::{
    domain::{Fault, REAUTH, STORAGE},
    ports::Store as IdentityPort,
    services::{Call, Config, Output, Service},
};
use edaya_school::ports::onboarding::Vault;
use edaya_sqlite::identity::IdentityStore;
mod coordinator;
mod social;
mod upgrades;
pub(super) use coordinator::reserve_contact;
pub(super) mod owner;
use serde_json::json;

fn unavailable() -> worker::Error {
    worker::Error::RustError("Identity unavailable".into())
}
fn enabled(env: &Env, k: &str) -> bool {
    env.var(k).is_ok_and(|s| s.to_string() == "true")
}
fn phone_auth_available(env: &Env) -> bool {
    env.var("PHONE_AUTH_MODE")
        .is_ok_and(|s| s.to_string() == "whatsapp_first")
        && providers::whatsapp_available(env)
}
fn config(env: &Env) -> Result<Config> {
    Ok(Config {
        crypto: &edaya_crypto::Ring,
        secret: env.secret("BETTER_AUTH_SECRET")?.to_string(),
        keys: serde_json::from_str(&env.secret("ACCOUNT_SECURITY_KEYS")?.to_string())?,
        version: env.var("ACCOUNT_SECURITY_KEY_VERSION")?.to_string(),
        origin: env.var("EDAYA_PUBLIC_ORIGIN")?.to_string(),
        whatsapp: phone_auth_available(env),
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
pub struct Account {
    state: State,
    env: Env,
    ready: bool,
}

impl DurableObject for Account {
    fn new(state: State, env: Env) -> Self {
        let ready = partition::init(&state, Owner::Account);
        Self { state, env, ready }
    }
    async fn alarm(&self) -> Result<Response> {
        partition::alarm(&self.state, &self.env).await?;
        Response::empty()
    }
    async fn fetch(&self, req: Request) -> Result<Response> {
        if !self.ready {
            return reply(Err(Error::Forbidden));
        }
        #[cfg(any(feature = "local-fixtures", feature = "staging-seed"))]
        if req.method() == Method::Post
            && req.url()?.as_str() == "https://edaya.internal/dispatch"
            && partition::key(&self.state) == Some(Key::Account("fixture-runner".into()))
        {
            let mut req = req;
            return match call(&self.env, &req.json().await?).await {
                Ok(out) => Response::from_json(&json!({"ok":out})),
                Err(Fault(status, code)) => Response::from_json(
                    &json!({"error":code,"status":edaya_http::identity_status(status)}),
                ),
            };
        }
        partition::fetch(&self.state, &self.env, Owner::Account, req).await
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
    coordinator::perform(env, c).await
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
    let stub = env
        .durable_object("SCHOOLS")
        .and_then(|n| n.get_by_name(&Key::School(school.as_str().to_owned()).name()))
        .map_err(|_| STORAGE)?;
    let req = SchoolRequest {
        school,
        policy: None,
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
use edaya_application::identity as flow;
struct Accounts<'a> {
    env: &'a Env,
    otp: Option<&'static str>,
}
impl<'a> Accounts<'a> {
    fn new(env: &'a Env) -> Self {
        Self { env, otp: None }
    }
    fn otp_failure(&self, stage: &'static str) {
        if let Some(operation) = self.otp {
            worker::console_error!("otp.failure operation={} stage={}", operation, stage);
        }
    }
}
impl flow::AccountAccess for Accounts<'_> {
    async fn call(&self, c: &Call) -> Answer<Output> {
        call(self.env, c).await.inspect_err(|fault| {
            if *fault == STORAGE {
                self.otp_failure(if c.action == "delivery" {
                    "recording"
                } else {
                    "storage"
                });
            }
        })
    }
    async fn project(&self, event: &Value) -> Answer<()> {
        push_projection(self.env, event).await
    }
    async fn deliver(&self, d: &Value) -> Answer<&'static str> {
        providers::code(self.env, d, |stage| self.otp_failure(stage))
            .await
            .map_err(|_| STORAGE)
    }
}
impl flow::AccessPolicy for Accounts<'_> {
    fn require_strong(&self) -> bool {
        enabled(self.env, "REQUIRE_PRIVILEGED_TOTP")
    }
    async fn teacher(&self, scope: &Value, subject: &Value) -> Answer<()> {
        teacher(self.env, scope, subject).await
    }
    async fn bootstrap(&self, p: &domain::Principal, email: &Value) -> Answer<()> {
        platform(
            self.env,
            "internal-bootstrap-verified",
            json!({"subjectId":p.subject,"email":email}),
        )
        .await
        .map(|_| ())
    }
    async fn privileged(&self, p: &domain::Principal) -> Answer<bool> {
        accounts::privileged(self.env, p).await.map_err(|_| STORAGE)
    }
    async fn terms(&self, input: &Value) -> Answer<Value> {
        terms::accepted(self.env, input).await.inspect_err(|fault| {
            if fault.0 == edaya_identity::domain::FailureKind::Unavailable {
                self.otp_failure("terms");
            }
        })
    }
}
impl flow::InvitationAccess for Accounts<'_> {
    fn digest(&self, token: &str) -> Answer<String> {
        let secret = self
            .env
            .secret("EDAYA_INVITATION_SECRET")
            .map_err(|_| STORAGE)?
            .to_string();
        edaya_crypto::invitation::Security(Some(&secret))
            .digest(token)
            .map_err(|_| flow::BAD_CLAIM)
    }
    async fn review(&self, digest: String) -> Answer<Value> {
        platform(self.env, "internal-claim-review", json!(digest)).await
    }
    async fn contact(&self, id: &Value) -> Answer<Value> {
        platform(self.env, "internal-claim-contact", id.clone()).await
    }
    async fn accept(
        &self,
        id: &Value,
        request: &Value,
        subject: &Value,
        version: &Value,
    ) -> Answer<()> {
        platform(
            self.env,
            "internal-claim-accept",
            json!({"id":id,"requestId":request,"subjectId":subject,"version":version}),
        )
        .await
        .map(|_| ())
    }
}
pub(super) async fn principal(
    env: &Env,
    raw: String,
    local_teacher: bool,
) -> domain::Result<domain::Principal> {
    flow::principal(&Accounts::new(env), raw, local_teacher).await
}
async fn push_projection(env: &Env, event: &Value) -> Answer<()> {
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
        .and_then(|n| n.get_by_name(&Key::Platform.name()))
        .map_err(|_| STORAGE)?;
    if internal(stub, json!(req).to_string())
        .await
        .map_err(|_| STORAGE)?
        .status_code()
        != 200
    {
        return Err(STORAGE);
    }
    Ok(())
}
pub(super) async fn maintain(env: &Env) -> Result<()> {
    flow::maintain(&Accounts::new(env))
        .await
        .map_err(|_| unavailable())
}
pub(super) async fn private(env: &Env, path: &str, b: Value) -> Result<Response> {
    if path == "contact-code" {
        let status = providers::code(env, &b, |_| {}).await?;
        return Ok(Response::empty()?.with_status(if status == "accepted" { 204 } else { 503 }));
    }
    match flow::execute(&Accounts::new(env), &command(path, b)).await {
        Ok(v) => Response::from_json(&v.body),
        Err(Fault(s, code)) => Ok(Response::from_json(
            &json!({"code":code,"message":code.replace('_'," ")}),
        )?
        .with_status(edaya_http::identity_status(s))),
    }
}
const INVALID: Fault = Fault(
    edaya_identity::domain::FailureKind::Invalid,
    "invalid_request",
);
const MISSING: Fault = Fault(edaya_identity::domain::FailureKind::Missing, "not_found");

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
        return Err(Fault(
            edaya_identity::domain::FailureKind::UnsupportedFormat,
            "json_required",
        ));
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
async fn public(env: &Env, mut req: Request, allowed: bool, cookie: &str) -> Answer<Output> {
    let path = req.path();
    let action = path.strip_prefix("/auth/edaya/").unwrap_or_default();
    if action.starts_with("social/") {
        return social::handle(env, req, allowed, cookie).await;
    }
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
        let options = flow::SignInMethods {
            whatsapp: phone_auth_available(env),
            registration: enabled(env, "ALLOW_PUBLIC_ACCOUNT_REGISTRATION"),
            sms: false,
        };
        return flow::methods(options, async || {
            platform(env, "internal-teacher-codes", Value::Null)
                .await?
                .as_bool()
                .ok_or(STORAGE)
        })
        .await;
    }
    if req.method() != Method::Post || (!claim && !POST.contains(&action)) {
        return Err(MISSING);
    }
    if let Some(origin) = header(&req, "Origin") {
        if !allowed && var(env, "EDAYA_PUBLIC_ORIGIN").ok().as_ref() != Some(&origin) {
            return Err(Fault(
                edaya_identity::domain::FailureKind::Forbidden,
                "untrusted_origin",
            ));
        }
    } else if header(&req, "Cookie").is_some() {
        return Err(Fault(
            edaya_identity::domain::FailureKind::Forbidden,
            "origin_required",
        ));
    }
    let c = Call {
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
        return flow::claims(&Accounts::new(env), c, verify).await;
    }
    // Carry the public operation across delivery and its separate status write.
    let otp = match action {
        "otp/start" => Some("start"),
        "otp/resend" => Some("resend"),
        _ => None,
    };
    let mut c = c;
    c.defer_otp = otp.is_some() && c.body["requestId"].is_string();
    flow::authenticate(&Accounts { env, otp }, action, c).await
}
pub(super) async fn http(
    env: &Env,
    req: Request,
    trusted_origin: Option<&str>,
) -> Result<Response> {
    if req.path() == "/auth/edaya/social/callback/apple" {
        return social::callback(env, req).await;
    }
    let native = header(&req, "X-EDaya-Client").as_deref() == Some("native");
    let upgrade = native.then(|| upgrades::minimum(env, &req)).flatten();
    let api = env.var("EDAYA_PUBLIC_ORIGIN")?.to_string();
    let secure = api.starts_with("https://");
    let name = cookie_name(secure, trusted_origin.filter(|&origin| origin != api));
    let mut res = match public(env, req, trusted_origin.is_some(), &name).await {
        Ok(mut out) => {
            let mut cookie = None;
            if let Some(binding) = out
                .body
                .as_object_mut()
                .and_then(|v| v.remove("_binding"))
                .and_then(|v| v.as_str().map(str::to_owned))
            {
                cookie = Some(format!(
                    "{name}_flow={binding}; Path=/; HttpOnly; SameSite=Lax; Max-Age=900{}",
                    if secure { "; Secure" } else { "" }
                ));
            }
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
                .with_status(edaya_http::identity_status(status))
        }
    };
    if res.status_code() == 200
        && let Some(minimum) = upgrade
    {
        res.headers_mut()
            .set("X-Edaya-Upgrade-Minimum", &minimum.to_string())?;
    }
    res.headers_mut().set("Cache-Control", "no-store")?;
    Ok(res)
}
