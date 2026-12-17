//! Resolve public requests to the appropriate school, platform or identity context.

use super::*;
use edaya_application::access as auth;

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
    let principal = identity::principal(
        env,
        authorization,
        annual::accepts(req.method().as_ref(), &req.path()),
    )
    .await?;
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
        auth::unrestricted(&principal)?;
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
        auth::unrestricted(&principal)?;
        if header(req, "X-Actor-Kind").as_deref() != Some("platform")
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
    let provided = [
        "X-School-Id",
        "X-Actor-Id",
        "X-Actor-Kind",
        "X-Academic-Year-Id",
    ]
    .iter()
    .any(|h| header(req, h).is_some());
    let implicit = auth::implicit(&principal, provided, grants, onboarding, async || {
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
        Ok(profiles)
    })
    .await?;
    let school = auth::select_school(
        &principal,
        header(req, "X-School-Id")
            .map(|s| SchoolId::new(&s))
            .transpose()?
            .or_else(|| implicit.as_ref().map(|p| p.school_id.clone())),
    )?;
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

pub(super) async fn route(mut req: Request, env: &Env) -> Result<Response> {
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
    let strong = env
        .var("REQUIRE_PRIVILEGED_TOTP")
        .is_ok_and(|s| s.to_string() == "true");
    let p = match &input {
        Target::Discover(p)
        | Target::Create(p, _)
        | Target::Inbox(p, _)
        | Target::Catalog(p, _) => p,
        Target::Platform(r) => &r.principal,
        Target::School(r) => &r.principal,
    };
    let p = p.clone();
    match auth::drive(
        strong,
        &p,
        async || accounts::privileged(env, &p).await,
        async move || dispatch_target(input, req, env).await,
    )
    .await?
    {
        auth::Admission::Authorized(res) => Ok(res),
        auth::Admission::Reauthenticate => {
            let mut res = Response::from_json(
            &serde_json::json!({"message":"Authenticator enrollment or reauthentication required"}),
        )?
        .with_status(403);
            res.headers_mut().set("Cache-Control", "no-store")?;
            Ok(res)
        }
    }
}

async fn dispatch_target(input: Target, external_request: Request, env: &Env) -> Result<Response> {
    let (stub, payload) = match input {
        Target::Catalog(_, v) => return reply(Ok(v)),
        Target::Create(principal, body) => {
            return onboarding::create(env, &external_request, principal, body).await;
        }
        Target::Inbox(principal, id) => {
            return link::inbox(env, &external_request, principal, id).await;
        }
        Target::Discover(principal) => return discover(env, principal).await,
        Target::School(req) => {
            if notifications::has_adapter(env, &req) {
                return notifications::inspect(env, req).await;
            }
            if annual::accepts(&req.method, &req.path) {
                let cache_key = (req.method == "GET" && req.path == "/core/directory/students")
                    .then(|| serde_json::to_string(&req))
                    .transpose()?;
                let result = annual::route(env, req).await?;
                return match cache_key {
                    Some(payload) => directory_response(&external_request, payload, result).await,
                    None => Ok(result),
                };
            }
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
            if req.path.starts_with("/core/me/messaging") {
                return messaging::handle(env, req).await;
            }
            (
                env.durable_object("SCHOOLS")?
                    .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?,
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
            env.durable_object("PLATFORM")?
                .get_by_name(&Key::Platform.name())?,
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
        let result = internal(stub, payload.clone()).await?;
        return directory_response(&req, payload, result).await;
    }
    internal(stub, payload).await
}
async fn directory_response(
    req: &Request,
    payload: String,
    mut result: Response,
) -> Result<Response> {
    if result.status_code() != 200 {
        return Ok(result);
    }
    // Only revalidate after all authorization checks, scoped to this exact representation.
    let bytes = result.bytes().await?;
    let (etag, unchanged) = edaya_http::cache::revalidate(
        payload.as_bytes(),
        &bytes,
        header(req, "If-None-Match").as_deref(),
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
    response.headers_mut().set(
        "Vary",
        "Authorization, X-Actor-Kind, X-Actor-Id, X-School-Id, X-Academic-Year-Id, Accept-Language",
    )?;
    Ok(response)
}

use super::remote::{Failure, Remote, checked, respond};
struct Directory<'a>(&'a Env);
impl edaya_application::access::Directory for Directory<'_> {
    type Error = Failure;
    async fn candidates(&self, p: &domain::Principal) -> Remote<Vec<SchoolId>> {
        let result = partition::send(
            self.0,
            Key::Account(p.subject.as_str().to_owned()),
            partition::Command::Candidates,
        )
        .await?;
        Ok(checked(result)?.json().await?)
    }
    async fn live_profiles(
        &self,
        principal: &domain::Principal,
        candidates: Vec<SchoolId>,
    ) -> Remote<Vec<domain::Identity>> {
        let env = self.0;
        let path = "/core/authorization/profiles";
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
                        .get_by_name(&Key::School(request.school.as_str().to_owned()).name())?;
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
                _ => return Err(Error::Storage.into()),
            }
        }
        Ok(profiles)
    }
}
async fn discover(env: &Env, principal: domain::Principal) -> Result<Response> {
    match edaya_application::access::discover(&Directory(env), &principal).await {
        Ok(profiles) => reply(Ok(serde_json::json!({"profiles":profiles}))),
        Err(e) => respond(Err(e)),
    }
}
