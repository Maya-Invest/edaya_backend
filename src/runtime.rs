use edaya_domain::{self as domain, ActorId, Error, Instant, SchoolId, YearId};
use edaya_http::{SchoolRequest, bearer::Jwks, platform::PlatformRequest};
use edaya_sqlite::{SCHEMA, Sql, Store};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;
use worker::{
    Context, DurableObject, Env, Method, Request, RequestInit, Response, Result, SqlStorage,
    SqlStorageValue, State, durable_object, event,
};

mod accounts;
#[cfg(feature = "staging-seed")]
mod demo;
mod identity;
pub use identity::Identity;
mod documents;
mod files;
mod imports;
mod invitation;
mod link;
mod messaging;
mod notifications;
mod onboarding;
mod projection;
mod providers;
mod terms;
use edaya_application::projection::SchoolChanges;
mod support;
fn now() -> Instant {
    Instant::from_timestamp_millis(worker::Date::now().as_millis() as i64)
        .expect("valid system time")
}
async fn wake_before(state: &State, delay: i64) -> Result<()> {
    let storage = state.storage();
    if storage
        .get_alarm()
        .await?
        .is_none_or(|due| due > now().timestamp_millis() + delay)
    {
        storage.set_alarm(delay).await?;
    }
    Ok(())
}
fn reply(result: domain::Result<Value>) -> Result<Response> {
    let (status, data) = edaya_http::response(result);
    // Scope selectors use the serialized tagged union as their identity.
    // Emit the discriminator first without changing canonical storage JSON.
    #[derive(serde::Serialize, Deserialize)]
    struct ScopeResolution {
        scopes: Vec<domain::Scope>,
        #[serde(flatten)]
        rest: serde_json::Map<String, Value>,
    }
    let mut response = if data.get("resolution").is_some() && data["scopes"].is_array() {
        Response::from_json(&serde_json::from_value::<ScopeResolution>(data)?)?
    } else {
        Response::from_json(&data)?
    }
    .with_status(status);
    if status == 401 {
        response.headers_mut().set("WWW-Authenticate", "Bearer")?;
    }
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(response)
}
fn var(env: &Env, name: &str) -> domain::Result<String> {
    env.var(name)
        .map(|v| v.to_string())
        .map_err(|_| Error::Storage)
}
fn header(req: &Request, key: &str) -> Option<String> {
    req.headers()
        .get(key)
        .ok()
        .flatten()
        .map(|value| value.trim().to_owned())
        .filter(|v| !v.is_empty())
}

enum Target {
    Discover(domain::Principal),
    Catalog(domain::Principal, Value),
    Create(domain::Principal, Value),
    Inbox(domain::Principal, Option<String>),
    School(SchoolRequest),
    Platform(PlatformRequest),
}

async fn parse(req: &mut Request, env: &Env) -> domain::Result<Target> {
    if let Some(token) = req.path().strip_prefix(edaya_http::files::PREFIX) {
        return files::links(env)?
            .open(req.method().as_ref(), token, now())
            .map(Target::School);
    }
    let authorization = header(req, "Authorization").ok_or(Error::Unauthorized)?;
    let principal = if env.durable_object("IDENTITY_DB").is_ok() {
        identity::principal(env, authorization).await?
    } else {
        let keys: Jwks =
            serde_json::from_str(&var(env, "EDAYA_JWKS")?).map_err(|_| Error::Storage)?;
        keys.verify(
            &authorization,
            &var(env, "EDAYA_ISSUER")?,
            &var(env, "EDAYA_AUDIENCE")?,
            now().timestamp(),
        )?
    };
    if req.method() == Method::Get && req.path() == "/core/authorization/profiles" {
        return Ok(Target::Discover(principal));
    }
    if req.method() == Method::Get && req.path() == "/public/me/invitations" {
        return Ok(Target::Inbox(principal, None));
    }
    if req.method() == Method::Post
        && let Some(id) = req
            .path()
            .strip_prefix("/public/me/invitations/")
            .and_then(|v| v.strip_suffix("/accept"))
            .filter(|v| !v.is_empty() && !v.contains('/'))
    {
        return Ok(Target::Inbox(principal, Some(id.to_owned())));
    }
    let body = if req.method() == Method::Post {
        let limit = if req.path() == "/core/imports/submit" {
            edaya_http::imports::MAX_BASE64 + 4096
        } else {
            1_048_576
        };
        let mut bytes = Vec::new();
        let mut chunks = req
            .stream()
            .map_err(|_| Error::Invalid("Missing request body"))?;
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(|_| Error::Invalid("Invalid request body"))?;
            if bytes.len() + chunk.len() > limit {
                return Err(Error::Invalid("Request too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::Invalid("Invalid JSON"))?
    } else {
        let url = req.url().map_err(|_| Error::Invalid("Invalid URL"))?;
        Value::Object(
            url.query_pairs()
                .map(|(k, v)| (k.into_owned(), Value::String(v.into_owned())))
                .collect(),
        )
    };
    if req.path().starts_with("/core/onboarding/") {
        if principal.teacher_scope.is_some() {
            return Err(Error::Forbidden);
        }
        if req.method() == Method::Get && req.path() != "/core/onboarding/account-status" {
            return Ok(Target::Catalog(
                principal,
                edaya_http::onboarding::catalog(&req.path(), body)?,
            ));
        }
        if req.method() == Method::Post
            && matches!(
                req.path().as_str(),
                "/core/onboarding/provision" | "/core/onboarding/register-school"
            )
        {
            return Ok(Target::Create(principal, body));
        }
    }
    if req.path().starts_with("/core/platform/")
        || req.path() == "/core/platform-users"
        || req.path().starts_with("/core/platform-users/")
        || (req.path() == "/core/authorization/permission-catalog"
            && header(req, "X-Actor-Kind").as_deref() == Some("platform"))
    {
        if header(req, "X-Actor-Kind").as_deref() != Some("platform")
            || principal.teacher_scope.is_some()
            || ["X-School-Id", "X-Actor-Id", "X-Academic-Year-Id"]
                .iter()
                .any(|k| header(req, k).is_some())
        {
            return Err(Error::Forbidden);
        }
        return Ok(Target::Platform(PlatformRequest {
            principal,
            body,
            method: req.method().to_string(),
            path: req.path(),
        }));
    }
    // The browser asks for grants before selecting a school on a non-staff
    // login. Only a unique, active identity can supply that missing scope.
    let grants =
        req.method() == Method::Get && req.path() == "/core/authorization/effective-grants";
    let onboarding = matches!(
        (req.method(), req.path().as_str()),
        (Method::Post, "/core/onboarding/complete-wizard")
            | (Method::Post, "/core/onboarding/invite-staff-members")
            | (Method::Get, "/core/onboarding/account-status")
    );
    let implicit = if (grants || onboarding)
        && principal.teacher_scope.is_none()
        && [
            "X-School-Id",
            "X-Actor-Id",
            "X-Actor-Kind",
            "X-Academic-Year-Id",
        ]
        .iter()
        .all(|h| header(req, h).is_none())
    {
        let mut response = discover(env, principal.clone())
            .await
            .map_err(|_| Error::Storage)?;
        if response.status_code() != 200 {
            return Err(Error::Storage);
        }
        #[derive(Deserialize)]
        struct Discovered {
            profiles: Vec<domain::Identity>,
        }
        let profiles = response
            .json::<Discovered>()
            .await
            .map_err(|_| Error::Storage)?
            .profiles;
        Some(edaya_application::implicit_identity(profiles, onboarding)?)
    } else {
        None
    };
    let school = header(req, "X-School-Id")
        .map(|s| SchoolId::new(&s))
        .transpose()?
        .or_else(|| implicit.as_ref().map(|p| p.school_id.clone()))
        .or_else(|| {
            principal
                .teacher_scope
                .as_ref()
                .map(|s| s.school_id.clone())
        })
        .ok_or(Error::Forbidden)?;
    if school.as_str().len() > 256
        || principal
            .teacher_scope
            .as_ref()
            .is_some_and(|s| s.school_id != school)
    {
        return Err(Error::Forbidden);
    }
    let actor = header(req, "X-Actor-Id")
        .map(|s| ActorId::new(&s))
        .transpose()?
        .or_else(|| implicit.as_ref().map(|p| p.actor_id.clone()));
    let year = header(req, "X-Academic-Year-Id")
        .map(|s| YearId::new(&s))
        .transpose()?;
    let kind = header(req, "X-Actor-Kind")
        .map(|s| serde_json::from_value(Value::String(s)).map_err(|_| Error::Forbidden))
        .transpose()?
        .or_else(|| implicit.map(|p| p.kind));
    Ok(Target::School(SchoolRequest {
        policy: None,
        principal,
        school,
        actor,
        kind,
        year,
        path: req.path(),
        method: req.method().to_string(),
        body,
    }))
}

async fn route(mut req: Request, env: &Env) -> Result<Response> {
    // Existing web clients gate login on a successful GET /reference.
    if req.method() == Method::Get && req.path() == "/reference" {
        return Response::from_json(&serde_json::json!({"service":"EDaya API"}));
    }
    if !req.path().starts_with("/core/") && !req.path().starts_with("/public/me/invitations") {
        return reply(Err(Error::Missing));
    }
    // Published curriculum data is public and contains no tenant data.
    if req.method() == Method::Get
        && (req.path() == "/core/onboarding/datasets"
            || req.path().starts_with("/core/onboarding/datasets/")
            || req.path() == "/core/onboarding/structure-templates")
    {
        let query = req
            .url()?
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), Value::String(v.into_owned())))
            .collect();
        return reply(edaya_http::onboarding::catalog(
            &req.path(),
            Value::Object(query),
        ));
    }
    let input = match parse(&mut req, env).await {
        Ok(value) => value,
        Err(err) => return reply(Err(err)),
    };
    if env
        .var("REQUIRE_PRIVILEGED_TOTP")
        .is_ok_and(|s| s.to_string() == "true")
    {
        let p = match &input {
            Target::Discover(p)
            | Target::Create(p, _)
            | Target::Inbox(p, _)
            | Target::Catalog(p, _) => p,
            Target::Platform(r) => &r.principal,
            Target::School(r) => &r.principal,
        };
        if p.assurance != domain::Assurance::Strong && accounts::privileged(env, p).await? {
            let mut res=Response::from_json(&serde_json::json!({"message":"Authenticator enrollment or reauthentication required"}))?.with_status(403);
            res.headers_mut().set("Cache-Control", "no-store")?;
            return Ok(res);
        }
    }
    let external_request = req;
    let (stub, payload) = match input {
        Target::Catalog(_, v) => return reply(Ok(v)),
        Target::Create(principal, body) => {
            return onboarding::create(env, &external_request, principal, body).await;
        }
        Target::Inbox(principal, id) => {
            return link::inbox(env, &external_request, principal, id).await;
        }
        Target::Discover(principal) => return discover(env, principal).await,
        Target::School(mut req) => {
            let lookup = PlatformRequest {
                method: "GET".into(),
                path: "internal-school-policy".into(),
                principal: req.principal.clone(),
                body: serde_json::to_value(&req.school)?,
            };
            let platform = env.durable_object("PLATFORM")?.get_by_name("platform")?;
            let mut context = internal(platform, serde_json::to_string(&lookup)?).await?;
            if context.status_code() != 200 {
                return reply(Err(Error::Storage));
            }
            req.policy = Some(context.json().await?);
            if req.method == "POST" && req.path.starts_with("/core/imports/") {
                return imports::handle(env, req).await;
            }
            if edaya_http::files::external(&req.method, &req.path) {
                return files::handle(env, external_request, req).await;
            }
            if req.method == "POST" && req.path == "/core/onboarding/complete-wizard" {
                return onboarding::complete(env, req).await;
            }
            if req.method == "POST"
                && (req.path.starts_with("/core/school-administration/support/")
                    || req
                        .path
                        .starts_with("/core/school-administration/preferences/")
                    || req
                        .path
                        .starts_with("/core/school-administration/ownership/"))
            {
                return support::school(env, req).await;
            }
            if edaya_http::quick_code::path(&req.path).is_some() {
                return accounts::quick_code(env, req).await;
            }
            if notifications::has_adapter(env, &req) {
                return notifications::inspect(env, req).await;
            }
            if req.path.starts_with("/core/me/messaging") {
                return messaging::handle(env, req).await;
            }
            (
                env.durable_object("SCHOOLS")?
                    .get_by_name(req.school.as_str())?,
                serde_json::to_string(&req)?,
            )
        }
        Target::Platform(req)
            if req.method == "POST"
                && matches!(
                    req.path.as_str(),
                    "/core/platform-users"
                        | "/core/platform/accounts/inspect"
                        | "/core/platform/accounts/revoke-sessions"
                ) =>
        {
            return accounts::handle(env, req).await;
        }
        Target::Platform(req)
            if req.method == "POST" && req.path == "/core/platform/support/read" =>
        {
            return support::read(env, req).await;
        }
        Target::Platform(req) => (
            env.durable_object("PLATFORM")?.get_by_name("platform")?,
            serde_json::to_string(&req)?,
        ),
    };
    let req = external_request;
    if req.method() == Method::Get
        && matches!(
            req.path().as_str(),
            "/core/directory/students"
                | "/core/directory/guardians"
                | "/core/directory/teachers"
                | "/core/directory/staff"
        )
    {
        let mut result = internal(stub, payload.clone()).await?;
        if result.status_code() != 200 {
            return Ok(result);
        }
        // Only revalidate after all authorization checks, scoped to this exact representation.
        let bytes = result.bytes().await?;
        let (etag, unchanged) = edaya_http::cache::revalidate(
            payload.as_bytes(),
            &bytes,
            header(&req, "If-None-Match").as_deref(),
        );
        let mut response = if unchanged {
            Response::empty()?.with_status(304)
        } else {
            let mut page = Response::from_bytes(bytes)?;
            page.headers_mut().set("Content-Type", "application/json")?;
            page
        };
        response.headers_mut().set("ETag", &etag)?;
        response
            .headers_mut()
            .set("Cache-Control", "private, no-cache")?;
        response.headers_mut().set("Vary","Authorization, X-Actor-Kind, X-Actor-Id, X-School-Id, X-Academic-Year-Id, Accept-Language")?;
        return Ok(response);
    }
    internal(stub, payload).await
}

async fn internal(stub: worker::Stub, payload: String) -> Result<Response> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(payload.into()));
    stub.fetch_with_request(Request::new_with_init(
        "https://edaya.internal/dispatch",
        &init,
    )?)
    .await
}

async fn discover(env: &Env, principal: domain::Principal) -> Result<Response> {
    let path = "/core/authorization/profiles";
    let lookup = PlatformRequest {
        method: "GET".into(),
        path: path.into(),
        principal: principal.clone(),
        body: Value::Null,
    };
    let index = env.durable_object("PLATFORM")?.get_by_name("platform")?;
    let mut response = internal(index, serde_json::to_string(&lookup)?).await?;
    if response.status_code() != 200 {
        return Ok(response);
    }
    let candidates: Vec<SchoolId> = response.json().await?;
    // Candidate schools are independent routing hints. Keep a bounded number
    // of reads in flight and consume replies in the same order as the index.
    let mut replies = futures_util::stream::iter(candidates)
        .map(|school| {
            let request = SchoolRequest {
                policy: None,
                school,
                principal: principal.clone(),
                actor: None,
                kind: None,
                year: None,
                path: path.into(),
                method: "GET".into(),
                body: Value::Null,
            };
            async move {
                let stub = env
                    .durable_object("SCHOOLS")?
                    .get_by_name(request.school.as_str())?;
                internal(stub, serde_json::to_string(&request)?).await
            }
        })
        .buffered(4);
    let mut profiles = vec![];
    while let Some(response) = replies.next().await {
        let mut school_response = response?;
        match school_response.status_code() {
            200 => profiles.extend(school_response.json::<Vec<domain::Identity>>().await?),
            403 => continue,
            _ => return reply(Err(Error::Storage)),
        }
    }
    edaya_application::order_profiles(&mut profiles);
    reply(Ok(serde_json::json!({"profiles":profiles})))
}

#[event(fetch)]
pub async fn main(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    #[cfg(feature = "local-fixtures")]
    // The comparison harness uses the pinned reference issuer.
    if req.path().starts_with("/auth/edaya/") && env.durable_object("IDENTITY_DB").is_err() {
        if let Ok(identity) = env.service("IDENTITY")
            && let Ok(response) = identity.fetch_request(req).await
        {
            return Ok(response);
        }
        let mut res = Response::from_json(&serde_json::json!({"code":"identity_unavailable"}))?
            .with_status(503);
        res.headers_mut().set("Cache-Control", "no-store")?;
        return Ok(res);
    }
    let origin = header(&req, "Origin");
    let allowed = origin.as_ref().is_some_and(|origin| {
        env.var("EDAYA_ORIGINS")
            .is_ok_and(|v| v.to_string().split(',').any(|s| s.trim() == origin))
    });
    let mut res = if req.method() == Method::Options {
        if !allowed {
            return reply(Err(Error::Forbidden));
        }
        let mut preflight = Response::empty()?.with_status(204);
        preflight
            .headers_mut()
            .set("Access-Control-Allow-Methods", "GET, POST, PUT, OPTIONS")?;
        preflight
            .headers_mut()
            .set("Access-Control-Max-Age", "600")?;
        preflight.headers_mut().set("Access-Control-Allow-Headers","Authorization, Content-Type, X-School-Id, X-Actor-Id, X-Actor-Kind, X-Academic-Year-Id, If-None-Match, X-Edaya-Client, X-Request-Id, Idempotency-Key")?;
        preflight
    } else if req.path().starts_with("/auth/edaya/")
        || req.path() == "/.well-known/jwks.json"
        || (req.path().starts_with("/public/invitation-claims/")
            && env.durable_object("IDENTITY_DB").is_ok())
    {
        identity::http(&env, req, allowed).await?
    } else if req.method() == Method::Post
        && matches!(
            req.path().as_str(),
            "/public/invitation-claims/verify" | "/public/invitation-claims/complete"
        )
    {
        #[cfg(not(feature = "local-fixtures"))]
        {
            reply(Err(Error::Storage))?
        }
        #[cfg(feature = "local-fixtures")]
        match env.service("CLAIM_IDENTITY") {
            Ok(service) => match service.fetch_request(req).await {
                Ok(response) => {
                    let headers = response.headers().clone();
                    headers.set("Cache-Control", "no-store")?;
                    response.with_headers(headers)
                }
                Err(_) => reply(Err(Error::Storage))?,
            },
            Err(_) => reply(Err(Error::Storage))?,
        }
    } else {
        match route(req, &env).await {
            Ok(r) => r,
            Err(_) => reply(Err(Error::Storage))?,
        }
    };
    if let Some(origin) = origin.filter(|_| allowed) {
        // Fetch responses from Durable Objects carry immutable headers.
        let headers = res.headers().clone();
        res = res.with_headers(headers);
        res.headers_mut()
            .set("Access-Control-Allow-Origin", &origin)?;
        res.headers_mut().append("Vary", "Origin")?;
        res.headers_mut()
            .set("Access-Control-Allow-Credentials", "true")?;
        res.headers_mut()
            .set("Access-Control-Expose-Headers", "ETag")?;
    }
    Ok(res)
}

#[durable_object]
pub struct School {
    state: State,
    schema_ready: bool,
    env: Env,
}

struct Driver(SqlStorage);
impl Driver {
    fn run(&self, sql: &str, args: &[&str]) -> domain::Result<worker::SqlCursor> {
        let values: Vec<_> = args.iter().map(|s| SqlStorageValue::from(*s)).collect();
        self.0.exec(sql, values).map_err(|err| {
            worker::console_error!("SQLite statement failed: {}", err);
            Error::Storage
        })
    }
}
impl Sql for Driver {
    fn execute(&self, sql: &str, args: &[&str]) -> domain::Result<()> {
        self.run(sql, args).map(|_| ())
    }
    fn documents(&self, sql: &str, args: &[&str]) -> domain::Result<Vec<String>> {
        #[derive(Deserialize)]
        struct Row {
            doc: String,
        }
        self.run(sql, args)?
            .to_array::<Row>()
            .map(|rows| rows.into_iter().map(|v| v.doc).collect())
            .map_err(|_| Error::Storage)
    }
}

impl DurableObject for School {
    fn new(state: State, _env: Env) -> Self {
        let db = Driver(state.storage().sql());
        let schema_ready = db.execute(SCHEMA, &[]).is_ok();
        #[cfg(feature = "staging-seed")]
        let schema_ready = schema_ready && db.execute(edaya_sqlite::demo::MARKERS, &[]).is_ok();
        Self {
            state,
            schema_ready,
            env: _env,
        }
    }
    async fn fetch(&self, mut req: Request) -> Result<Response> {
        if !self.schema_ready {
            return reply(Err(Error::Storage));
        }
        #[cfg(feature = "staging-seed")]
        if req.path() == "/demo" {
            return demo::school(self, req).await;
        }
        let input: SchoolRequest = req.json().await?;
        if input.policy.is_none()
            && !matches!(
                input.path.as_str(),
                "/core/authorization/profiles"
                    | "internal-language-copy"
                    | "internal-school-privileges"
                    | "internal-account-linked"
                    | "internal-support-view"
                    | "internal-owner-apply"
                    | "internal-profile-review"
                    | "internal-profile-contact"
                    | "internal-profile-claim"
                    | "internal-profile-accept"
                    | "internal-profile-list"
                    | "internal-profile-mail"
                    | "internal-profile-complete"
            )
        {
            return reply(Err(Error::Forbidden));
        }
        if self.state.id().name().as_deref() != Some(input.school.as_str()) {
            return reply(Err(Error::Forbidden));
        }
        #[cfg(feature = "local-fixtures")]
        let fixtures = self.env.var("EDAYA_FIXTURES").ok().map(|v| v.to_string());
        let secret = self
            .env
            .secret("EDAYA_INVITATION_SECRET")
            .ok()
            .map(|v| v.to_string());
        let email = providers::available(&self.env, "PROFILE_MAIL");
        let methods = notifications::methods(&self.env);
        let school = input.school.clone();
        let publishes = link::publishes(&input.path);
        let linking = input.path == "/core/commands/link-actor-subject";
        let grading = matches!(
            input.path.as_str(),
            "/core/commands/configure-grading" | "/core/commands/retry-grading"
        );
        let documents = input.path == "internal-operation-retry"
            || matches!(
                input.path.as_str(),
                "/core/commands/request-document-issuance"
                    | "/core/commands/publish-report-comment-correction"
                    | "/core/commands/publish-report-card-result"
                    | "/core/commands/request-document-issuance-batch"
                    | "/core/commands/retry-document-issuance"
                    | "/core/commands/correct-document-issuance"
            );
        let feedback = input.path.starts_with("/core/commands/")
            && input.path.ends_with("-family-feedback-campaign");
        let billing = input.path.ends_with("-catalog-service")
            || input.path.ends_with("-academic-year-profile")
            || matches!(
                input.path.as_str(),
                "/core/commands/enroll-student"
                    | "/core/commands/close-enrollment"
                    | "/core/commands/promote-student"
                    | "/core/commands/transfer-student"
                    | "/core/commands/graduate-student"
                    | "/core/commands/retry-auto-billing"
            );
        let importing = input.path == "/core/imports/confirm";
        let file_work = input.path.ends_with("-upload")
            || input.path.starts_with("internal-file-")
            || input.path.contains("student-photo")
            || input.path.contains("issuance-asset")
            || input.path.ends_with("teacher-signature");
        let dispatching =
            input.method == "POST" && providers::available(&self.env, "NOTIFICATIONS");
        if importing
            || documents
            || grading
            || publishes
            || linking
            || feedback
            || billing
            || dispatching
            || file_work
        {
            wake_before(
                &self.state,
                if documents || importing || dispatching {
                    200
                } else if grading || feedback || billing {
                    2000
                } else {
                    30000
                },
            )
            .await?;
        }
        let usage =
            input.path.starts_with("/core/") && input.path != "/core/authorization/profiles";
        let response = transact(&self.state, move |db| {
            #[cfg(feature = "local-fixtures")]
            if let Some(raw) = fixtures
                && db
                    .documents("SELECT school_id AS doc FROM school", &[])?
                    .is_empty()
            {
                let schools: Vec<edaya_sqlite::InitialSchool> =
                    serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
                if let Some(seed) = schools.iter().find(|s| s.school.id == input.school) {
                    seed.initialize(&db)?;
                }
            }
            if input.path == "internal-provision" {
                let repo = Store::for_setup(db, &input.school)?;
                return edaya_http::onboarding::setup(&repo, input, secret.as_deref(), email, now);
            }
            let repo = Store::open(db, &input.school)?;
            if input.path == "internal-language-copy" {
                // Directory entries are hints. Never write an account choice into an unrelated school.
                if !edaya_application::Profiles::profiles(&repo, &input.principal.subject)?
                    .is_empty()
                {
                    let change = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                    edaya_application::projection::language(
                        &repo,
                        &input.principal.subject,
                        change,
                    )?;
                }
                return Ok(Value::Null);
            }
            if input.path == "internal-operation-retry" {
                if input
                    .policy
                    .is_none_or(|p| !p.active || p.school_id != input.school)
                {
                    return Err(Error::Forbidden);
                }
                let ticket = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                return Ok(Value::Bool(edaya_application::projection::retry(
                    &repo,
                    &ticket,
                    now(),
                )?));
            }
            if input.path == "internal-teacher-eligible" {
                let scope: domain::TeacherScope =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let policy = input.policy.as_ref().ok_or(Error::Forbidden)?;
                if scope.school_id != input.school {
                    return Err(Error::Forbidden);
                }
                return Ok(Value::Bool(edaya_application::quick_code::eligible(
                    &repo,
                    policy,
                    &scope,
                    &input.principal.subject,
                )?));
            }
            if input.path == "internal-owner-apply" {
                let plan = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let decision = edaya_application::claims::apply(&repo, &plan)?;
                return serde_json::to_value(decision).map_err(|_| Error::Storage);
            }
            if input.path == "internal-support-view" {
                let permit = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let view = edaya_application::support::view(&repo, permit)?;
                return serde_json::to_value(view).map_err(|_| Error::Storage);
            }
            if input.path == "internal-school-privileges" {
                return Ok(Value::Bool(edaya_application::accounts::school_privileged(
                    &repo,
                    &input.principal.subject,
                    now(),
                )?));
            }
            if input.path == "internal-account-linked" {
                let target = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                return Ok(Value::Bool(repo.linked_account(&target)?));
            }
            if input.path.starts_with("internal-profile-") {
                return edaya_http::link::internal(&repo, input, secret.as_deref(), now());
            }
            let at = now();
            let result = edaya_http::with_delivery(&repo, input, at, secret.as_deref(), methods)?;
            if usage {
                repo.seen(at)?;
            }
            Ok(result)
        })
        .await?;
        if usage
            && response.status_code() == 200
            && !Driver(self.state.storage().sql())
                .documents("SELECT 'change' AS doc FROM school_changes LIMIT 1", &[])
                .is_ok_and(|v| v.is_empty())
        {
            wake_before(&self.state, 1000).await?;
        }
        if linking
            && response.status_code() == 200
            && projection::publish(&self.env, &self.state, &school)
                .await
                .is_err()
        {
            worker::console_error!("School membership projection pending");
        }
        if publishes
            && response.status_code() == 200
            && link::publish(&self.env, &self.state, &school)
                .await
                .is_err()
        {
            worker::console_error!("School invitation projection pending");
        }
        Ok(response)
    }
    async fn alarm(&self) -> Result<Response> {
        let Some(name) = self.state.id().name() else {
            return reply(Err(Error::Forbidden));
        };
        let id =
            SchoolId::new(&name).map_err(|_| worker::Error::RustError("Missing school".into()))?;
        if Driver(self.state.storage().sql())
            .documents("SELECT school_id AS doc FROM school", &[])
            .is_ok_and(|v| v.is_empty())
        {
            return Response::empty();
        }
        let school = id.clone();
        let retention = var(&self.env, "EDAYA_DELIVERY_DETAIL_DAYS")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|n| *n > 0);
        let mut result = transact(&self.state, move |db| {
            let repo = Store::open(db, &school)?;
            let at = now();
            let grading = edaya_application::grading::advance(&repo, at)?;
            let feedback = edaya_application::feedback::advance(&repo, at)?;
            edaya_application::notifications::materialize(&repo, at)?;
            let more = if let Some(days) = retention {
                repo.expire_details(at - chrono::Duration::days(days.into()))?
            } else {
                false
            };
            Ok(serde_json::json!([grading || more, feedback]))
        })
        .await?;
        let (grades, feedback) = if result.status_code() == 200 {
            result.json::<(bool, Option<i64>)>().await?
        } else {
            (true, None)
        };
        if let Some(due) = feedback {
            wake_before(&self.state, (due - now().timestamp_millis()).max(1)).await?;
        }
        let importing = imports::advance(&self.state, &id).await?;
        let billing = advance_billing(&self.state, &id).await?;
        if documents::advance(&self.env, &self.state, &id).await? || grades || billing || importing
        {
            wake_before(&self.state, 1000).await?;
        }
        if notifications::advance(&self.env, &self.state, &id)
            .await
            .is_err()
        {
            wake_before(&self.state, 30000).await?;
        }
        if files::cleanup(&self.env, &self.state, &id).await.is_err() {
            wake_before(&self.state, 60000).await?;
        }
        if projection::publish(&self.env, &self.state, &id)
            .await
            .is_err()
        {
            wake_before(&self.state, 30000).await?;
        }
        if link::publish(&self.env, &self.state, &id).await.is_err() {
            wake_before(&self.state, 60000).await?;
        }
        Response::empty()
    }
}

#[durable_object]
pub struct Platform {
    state: State,
    schema_ready: bool,
    env: Env,
    #[cfg(feature = "staging-seed")]
    seeding: std::cell::Cell<bool>,
}
impl DurableObject for Platform {
    fn new(state: State, _env: Env) -> Self {
        let db = Driver(state.storage().sql());
        let schema_ready = db.execute(edaya_sqlite::platform::SCHEMA, &[]).is_ok();
        #[cfg(feature = "staging-seed")]
        let schema_ready = schema_ready && db.execute(edaya_sqlite::demo::MARKERS, &[]).is_ok();
        Self {
            state,
            schema_ready,
            env: _env,
            #[cfg(feature = "staging-seed")]
            seeding: std::cell::Cell::new(false),
        }
    }
    async fn fetch(&self, mut req: Request) -> Result<Response> {
        if !self.schema_ready {
            return reply(Err(Error::Storage));
        }
        if self.state.id().name().as_deref() != Some("platform") {
            return reply(Err(Error::Forbidden));
        }
        #[cfg(feature = "staging-seed")]
        if req.path() == "/demo" {
            return demo::run(self, req).await;
        }
        let input: PlatformRequest = req.json().await?;
        if input.method == "POST"
            && (matches!(
                input.path.as_str(),
                "internal-language-copy"
                    | "internal-publish-invites"
                    | "internal-publish-school"
                    | "internal-claim-accept"
                    | "internal-transfer-resume"
            ) || input.path == "/core/platform/operations/retry"
                || input.path.starts_with("/core/platform/schools/"))
        {
            wake_before(&self.state, 200).await?;
        }
        if let Some(res) = link::claims(self, &input).await? {
            return Ok(res);
        }
        let secret = self
            .env
            .secret("EDAYA_INVITATION_SECRET")
            .ok()
            .map(|v| v.to_string());
        let audit = edaya_http::platform::audit_action(&input)
            .map(|action| (input.principal.subject.clone(), action));
        #[cfg(feature = "local-fixtures")]
        let fixtures = self
            .env
            .var("EDAYA_PLATFORM_FIXTURES")
            .ok()
            .map(|v| v.to_string());
        let bootstrap = self
            .env
            .secret("EDAYA_PLATFORM_BOOTSTRAP")
            .ok()
            .map(|v| v.to_string());
        let transfer = matches!(
            input.path.as_str(),
            "internal-claim-accept" | "internal-transfer-resume"
        );
        let language_sync = input.path == "internal-language-copy";
        let privileges =
            (input.path == "internal-account-privileges").then(|| input.principal.clone());
        let mut response = transact(&self.state, move |db| {
            #[cfg(feature = "local-fixtures")]
            if let Some(raw) = fixtures
                && db
                    .documents("SELECT doc FROM system_settings", &[])?
                    .is_empty()
            {
                let seed: edaya_sqlite::platform::InitialPlatform =
                    serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
                seed.initialize(&db)?;
            }
            edaya_sqlite::platform::bootstrap(&db, bootstrap.as_deref(), now())?;
            if input.path == "internal-bootstrap-verified" {
                edaya_sqlite::platform::bootstrap_verified(&db, &input.body.to_string(), now())?;
                return Ok(Value::Null);
            }
            let repo = edaya_sqlite::platform::PlatformStore::new(db);
            if matches!(
                input.path.as_str(),
                "internal-publish-invites" | "internal-locate-invites" | "internal-queued-invites"
            ) {
                return link::index(&repo, input);
            }
            if input.method == "POST"
                && (input
                    .path
                    .starts_with("/core/platform/creation-invitations/")
                    || matches!(
                        input.path.as_str(),
                        "internal-mail-claim" | "internal-mail-complete" | "internal-ownership"
                    ))
            {
                return edaya_http::invitation::dispatch(&repo, input, secret.as_deref(), now());
            }
            if matches!(
                input.path.as_str(),
                "internal-claim-review" | "internal-claim-contact"
            ) {
                let item = edaya_application::claims::review(
                    &repo,
                    input
                        .body
                        .as_str()
                        .ok_or(Error::Invalid("Missing invitation"))?,
                    input.path == "internal-claim-review",
                    now(),
                )?;
                return serde_json::to_value(item).map_err(|_| Error::Storage);
            }
            if transfer {
                let plan = if input.path == "internal-transfer-resume" {
                    edaya_application::claims::Claims::outstanding(&repo, None)?
                } else {
                    let cmd = serde_json::from_value(input.body)
                        .map_err(|_| Error::Invalid("Invalid claim"))?;
                    edaya_application::claims::accept(&repo, cmd, now())?
                };
                return serde_json::to_value(plan).map_err(|_| Error::Storage);
            }
            if input.path == "internal-account-candidates" {
                let subject = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let ids = edaya_application::Directory::candidates(&repo, &subject)?;
                return serde_json::to_value(ids).map_err(|_| Error::Storage);
            }
            if input.path == "internal-project-revocation" {
                let event: domain::accounts::Event =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                if event.actor_id != input.principal.subject {
                    return Err(Error::Forbidden);
                }
                edaya_application::accounts::Ledger::project_revocation(&repo, &event)?;
                return Ok(Value::Null);
            }
            if input.path == "internal-school-changes" {
                let batch = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                edaya_application::projection::ingest(&repo, batch, now())?;
                return Ok(Value::Null);
            }
            if input.path == "internal-language-copy" {
                let change = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                edaya_application::projection::language(&repo, &input.principal.subject, change)?;
                return Ok(Value::Null);
            }
            if input.path == "internal-account-privileges" {
                let check =
                    edaya_application::accounts::privilege_check(&repo, &input.principal.subject)?;
                return serde_json::to_value(check).map_err(|_| Error::Storage);
            }
            if input.path == "internal-notification-policy" {
                let account: domain::messaging::Account =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                if account.subject_id != input.principal.subject {
                    return Err(Error::Forbidden);
                }
                let policy = edaya_application::platform::capabilities(&repo, &account.school_id)?;
                let prefs = edaya_application::messaging::Messaging::preferences(
                    repo.messaging(),
                    &account,
                )?;
                return serde_json::to_value((policy, prefs)).map_err(|_| Error::Storage);
            }
            if input.path == "internal-preferences" {
                let op = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let outcome = edaya_application::messaging::run(
                    repo.messaging(),
                    &input.principal.subject,
                    op,
                    now(),
                )?;
                return serde_json::to_value(outcome).map_err(|_| Error::Storage);
            }
            if input.path == "internal-teacher-codes" {
                return Ok(Value::Bool(
                    edaya_application::platform::Administration::settings(&repo)?
                        .settings
                        .teacher_codes_enabled,
                ));
            }
            if matches!(
                input.path.as_str(),
                "internal-admission"
                    | "internal-publish-school"
                    | "internal-release-school"
                    | "internal-wizard-completed"
            ) {
                return edaya_http::onboarding::administration(&repo, input, now());
            }
            if input.path == "internal-school-policy" {
                let id = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let mut policy = edaya_application::platform::capabilities(&repo, &id)?;
                if edaya_application::onboarding::Admissions::reservation(&repo, None, Some(&id))?
                    .is_some()
                {
                    policy.active = false;
                }
                return serde_json::to_value(policy).map_err(|_| Error::Storage);
            }
            if input.path == "/core/authorization/profiles" {
                let ids = edaya_application::candidate_schools(&repo, &input.principal)?;
                return serde_json::to_value(ids).map_err(|_| Error::Storage);
            }
            edaya_http::platform::dispatch(&repo, input, now())
        })
        .await?;
        if language_sync
            && response.status_code() == 200
            && projection::languages(self).await.is_err()
        {
            wake_before(&self.state, 30000).await?;
        }
        if let Some(p) = privileges
            && response.status_code() == 200
        {
            let check = response.json::<Option<Vec<SchoolId>>>().await?;
            return accounts::check_schools(&self.env, p, check).await;
        }
        if transfer && response.status_code() == 200 {
            if let Some(plan) = response.json::<Option<domain::claims::Transfer>>().await? {
                return invitation::apply(&self.env, &self.state, plan).await;
            }
            return reply(Ok(Value::Null));
        }
        // Failures are recorded after the command transaction has rolled back.
        if let Some((subject, action)) = audit
            && response.status_code() >= 400
            && response.status_code() != 401
        {
            use edaya_application::platform::Administration;
            let repo =
                edaya_sqlite::platform::PlatformStore::new(Driver(self.state.storage().sql()));
            if repo
                .log_attempt(&subject, action, response.status_code() == 403, now())
                .is_err()
            {
                worker::console_error!("Administration failure audit unavailable");
            }
        }
        Ok(response)
    }
    async fn alarm(&self) -> Result<Response> {
        if projection::languages(self).await.is_err() {
            wake_before(&self.state, 30000).await?;
        }
        if projection::retries(self).await.is_err() {
            wake_before(&self.state, 30000).await?;
        }
        Response::empty()
    }
}

async fn advance_billing(state: &State, id: &SchoolId) -> Result<bool> {
    use edaya_application::finance::{self, Finance};
    let school = id.clone();
    let attempted = Rc::new(RefCell::new(None));
    let checkpoint = attempted.clone();
    let mut response = transact(state, move |db| {
        let repo = Store::open(db, &school)?;
        let Some(run) = repo.next_run()? else {
            return Ok(Value::Bool(false));
        };
        checkpoint.replace(Some(run.id));
        Ok(Value::Bool(finance::advance(&repo, now())?))
    })
    .await?;
    if response.status_code() == 200 {
        return response.json::<bool>().await;
    }
    let school = id.clone();
    if let Some(run) = attempted.take() {
        transact(state, move |db| {
            finance::mark_failed(&Store::open(db, &school)?, &run, now())?;
            Ok(Value::Null)
        })
        .await?;
    }
    Ok(true)
}
async fn transact(
    state: &State,
    operation: impl FnOnce(Driver) -> domain::Result<Value> + 'static,
) -> Result<Response> {
    let storage = state.storage();
    let db = Driver(storage.sql());
    let output = Rc::new(RefCell::new(None));
    let dest = output.clone();
    let committed = storage
        .transaction(move |txn| async move {
            let result = operation(db);
            if result.is_err() {
                txn.rollback()?;
            }
            dest.replace(Some(result));
            Ok(())
        })
        .await;
    if committed.is_err() {
        return reply(Err(Error::Storage));
    }
    reply(output.take().unwrap_or(Err(Error::Storage)))
}
#[event(scheduled)]
pub async fn drain(_event: worker::ScheduledEvent, env: Env, _ctx: worker::ScheduleContext) {
    if env.durable_object("IDENTITY_DB").is_ok() && identity::maintain(&env).await.is_err() {
        worker::console_error!("Identity maintenance interrupted")
    }
    if invitation::resume(&env).await.is_err() {
        worker::console_error!("Ownership recovery interrupted")
    }
    if providers::available(&env, "PROFILE_MAIL") && link::drain(&env).await.is_err() {
        worker::console_error!("Profile invitation delivery interrupted")
    }
    if providers::available(&env, "ADMIN_MAIL") && invitation::drain(&env).await.is_err() {
        worker::console_error!("Invitation delivery interrupted")
    }
}
