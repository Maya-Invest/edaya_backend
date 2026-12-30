//! HTTP boundary. Never pass a client-supplied provider subject or internal action to Identity.
use super::*;
use flow::{
    AccessPolicy,
    social::{SchoolAcceptance, SchoolLink, link_school},
};
use worker::Url;
const ROOT: &str = "/auth/edaya/social/";
fn field(v: &Value) -> Answer<&str> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 8192)
        .ok_or(INVALID)
}
fn reply_json(body: Value) -> Answer<Output> {
    Ok(Output {
        body,
        ..Default::default()
    })
}
fn clients(env: &Env, app: &str) -> Answer<Value> {
    let value: Value = serde_json::from_str(
        &env.secret("EDAYA_SOCIAL_CLIENTS")
            .map_err(|_| MISSING)?
            .to_string(),
    )
    .map_err(|_| STORAGE)?;
    if !value[app].is_object() {
        return Err(MISSING);
    }
    Ok(value[app].clone())
}
fn origin(env: &Env) -> Answer<String> {
    var(env, "EDAYA_PUBLIC_ORIGIN").map_err(|_| STORAGE)
}
fn check_client(env: &Env, cfg: &Value, req: &Request, allowed: bool) -> Answer<()> {
    match header(req, "Origin") {
        Some(o) if allowed && cfg["origin"] == o => Ok(()),
        from if header(req, "X-EDaya-Client").as_deref() == Some("native")
            && from
                .as_ref()
                .is_none_or(|o| Some(o) == origin(env).ok().as_ref()) =>
        {
            Ok(())
        }
        _ => Err(REAUTH),
    }
}

thread_local! {static KEYS:RefCell<std::collections::HashMap<String,(i64,Value)>>=RefCell::default();}
async fn verify(provider: &str, token: &str, aud: &str, nonce: Option<&str>) -> Answer<Value> {
    let url = match provider {
        "google" => "https://www.googleapis.com/oauth2/v3/certs",
        "apple" => "https://appleid.apple.com/auth/keys",
        _ => return Err(INVALID),
    };
    let now = now().timestamp_millis() / 1000;
    let validate = |keys: &Value| match nonce {
        Some(n) => edaya_crypto::social::verify(token, keys, provider, aud, n, now),
        None if provider == "apple" => edaya_crypto::social::apple_event(token, keys, aud, now),
        _ => None,
    };
    let cached = KEYS.with(|k| k.borrow().get(provider).cloned());
    if let Some((at, keys)) = cached
        && now - at < 3600
    {
        if let Some(c) = validate(&keys) {
            return Ok(c);
        }
        if now - at < 60 {
            return Err(REAUTH);
        }
    }
    let mut response = worker::Fetch::Url(Url::parse(url).map_err(|_| STORAGE)?)
        .send()
        .await
        .map_err(|_| STORAGE)?;
    if response.status_code() != 200 {
        return Err(STORAGE);
    }
    let keys: Value = response.json().await.map_err(|_| STORAGE)?;
    let claims = validate(&keys);
    KEYS.with(|k| k.borrow_mut().insert(provider.into(), (now, keys)));
    claims.ok_or(REAUTH)
}

fn apple_secret(env: &Env, client: &str) -> Answer<String> {
    let secrets: Value = serde_json::from_str(
        &env.secret("EDAYA_APPLE_CLIENT_SECRETS")
            .map_err(|_| STORAGE)?
            .to_string(),
    )
    .map_err(|_| STORAGE)?;
    Ok(field(&secrets[client])?.to_owned())
}
async fn revoke(env: &Env, sealed: &str) -> Answer<()> {
    let raw = config(env)
        .map_err(|_| STORAGE)?
        .open("apple-revoke", sealed)?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| STORAGE)?;
    let client = field(&data["client"])?;
    let mut form = Url::parse("https://appleid.apple.com/auth/revoke").map_err(|_| STORAGE)?;
    form.query_pairs_mut()
        .append_pair("client_id", client)
        .append_pair("client_secret", &apple_secret(env, client)?)
        .append_pair("token", field(&data["refresh"])?)
        .append_pair("token_type_hint", "refresh_token");
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_redirect(worker::RequestRedirect::Manual)
        .with_body(Some(form.query().ok_or(STORAGE)?.into()));
    form.set_query(None);
    let mut req = Request::new_with_init(form.as_str(), &init).map_err(|_| STORAGE)?;
    req.headers_mut()
        .map_err(|_| STORAGE)?
        .set("Content-Type", "application/x-www-form-urlencoded")
        .map_err(|_| STORAGE)?;
    let response = worker::Fetch::Request(req)
        .send()
        .await
        .map_err(|_| STORAGE)?;
    if response.status_code() != 200 {
        return Err(STORAGE);
    }
    Ok(())
}
async fn exchange(env: &Env, client: &str, code: &str, web: bool) -> Answer<Value> {
    let secret = apple_secret(env, client)?;
    let mut form = Url::parse("https://appleid.apple.com/auth/token").map_err(|_| STORAGE)?;
    form.query_pairs_mut()
        .append_pair("client_id", client)
        .append_pair("client_secret", &secret)
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code);
    if web {
        form.query_pairs_mut().append_pair(
            "redirect_uri",
            &format!("{}{ROOT}callback/apple", origin(env)?),
        );
    }
    providers::post(
        "https://appleid.apple.com/auth/token",
        form.query().ok_or(INVALID)?.into(),
        None,
    )
    .await
    .map_err(|_| REAUTH)
}

// Android's Apple plugin returns to the caller through an explicit package intent.
// Wrap the short-lived code so neither it nor the ID token appears in the redirect.
pub(super) async fn callback(env: &Env, mut req: Request) -> Result<Response> {
    if req.method() != Method::Post
        || header(&req, "Content-Type")
            .is_none_or(|v| v.split(';').next() != Some("application/x-www-form-urlencoded"))
    {
        return Response::error("Invalid callback", 400);
    }
    let mut bytes = Vec::new();
    let mut stream = req.stream()?;
    while let Some(chunk) = stream.next().await {
        bytes.extend(chunk?);
        if bytes.len() > 16384 {
            return Response::error("Invalid callback", 400);
        }
    }
    let mut url = Url::parse("https://appleid.apple.com")?;
    url.set_query(Some(
        std::str::from_utf8(&bytes).map_err(|_| unavailable())?,
    ));
    let params: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    let Some((app, state)) = params.get("state").and_then(|s| s.split_once('.')) else {
        return Response::error("Invalid callback", 400);
    };
    let cfg = clients(env, app).map_err(|_| unavailable())?;
    let package = field(&cfg["androidPackage"]).map_err(|_| unavailable())?;
    if cfg["apple"]["enabled"] != true
        || !package
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._".contains(&c))
        || !state
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        || state.len() != 43
    {
        return Response::error("Invalid callback", 400);
    }
    let query = if let Some(code) = params.get("code") {
        let sealed=config(env)?.seal("apple-return",&json!({"code":code,"nonce":state,"app":app,"expires":now().timestamp_millis()+300000}).to_string()).map_err(|_|unavailable())?;
        format!("code={sealed}&state={app}.{state}")
    } else {
        "error=user_cancelled_authorize".into()
    };
    let mut r = Response::empty()?.with_status(303);
    r.headers_mut().set("Cache-Control", "no-store")?;
    r.headers_mut().set(
        "Location",
        &format!("intent://callback?{query}#Intent;package={package};scheme=signinwithapple;end"),
    )?;
    Ok(r)
}

async fn strong(env: &Env, id: &Value) -> Answer<bool> {
    if !enabled(env, "REQUIRE_PRIVILEGED_TOTP") || !id.is_string() {
        return Ok(false);
    }
    Accounts::new(env)
        .privileged(&domain::Principal {
            subject: serde_json::from_value(id.clone()).map_err(|_| INVALID)?,
            assurance: domain::Assurance::Verified,
            teacher_scope: None,
        })
        .await
}

struct Linking<'a> {
    env: &'a Env,
    request: &'a Request,
    contact: &'a Value,
    command: Call,
}

impl Linking<'_> {
    async fn identity(&mut self, action: &str, id: &str) -> Answer<()> {
        self.command.action = action.into();
        self.command.body["invitationId"] = json!(id);
        call(self.env, &self.command).await?;
        Ok(())
    }
}

impl SchoolLink for Linking<'_> {
    async fn eligible(&mut self) -> Answer<Vec<domain::onboarding::link::SessionInvite>> {
        link::eligible(self.env, self.contact.clone())
            .await
            .map_err(|_| STORAGE)
    }

    async fn select(&mut self, id: &str) -> Answer<()> {
        self.identity("social-select-school", id).await
    }

    async fn accept(&mut self, principal: domain::Principal, id: &str) -> SchoolAcceptance {
        school_acceptance(link::inbox(self.env, self.request, principal, Some(id.to_owned())).await)
    }

    async fn acknowledge(&mut self, id: &str) -> Answer<()> {
        self.identity("social-school", id).await
    }
}

fn school_acceptance(reply: Result<Response>) -> SchoolAcceptance {
    use SchoolAcceptance::*;
    match reply {
        Err(_) => Indeterminate(STORAGE),
        Ok(response) => match response.status_code() {
            200..=299 => Accepted,
            400 | 401 | 403 | 404 | 409 => Rejected,
            // School may have committed. Keep the existing public 400 for a
            // failed reply, distinct from an unavailable transport.
            _ => Indeterminate(INVALID),
        },
    }
}

pub(super) async fn handle(
    env: &Env,
    mut req: Request,
    allowed: bool,
    cookie: &str,
) -> Answer<Output> {
    let path = req.path();
    let action = path.strip_prefix(ROOT).ok_or(MISSING)?;
    if action == "apple/events" && req.method() == Method::Post {
        let app = req
            .url()
            .map_err(|_| INVALID)?
            .query_pairs()
            .find(|(k, _)| k == "application")
            .map(|(_, v)| v.into_owned())
            .ok_or(INVALID)?;
        let cfg = clients(env, &app)?;
        let payload = json_body(&mut req).await?;
        let event = verify(
            "apple",
            field(&payload["payload"])?,
            field(&cfg["apple"]["iosClientId"])?,
            None,
        )
        .await?;
        if matches!(
            event["type"].as_str(),
            Some("account-deleted" | "consent-revoked")
        ) {
            return call(env, &command("social-apple-event", event)).await;
        }
        return reply_json(json!({"success":true}));
    }
    let get = req.method() == Method::Get && action == "providers";
    if !get && req.method() != Method::Post {
        return Err(MISSING);
    }
    let credential = credential(&req, cookie);
    let ip = header(&req, "CF-Connecting-IP").unwrap_or_default();
    let b = if get {
        json!({"application":req.url().map_err(|_|INVALID)?.query_pairs().find(|(k,_)|k=="application").map(|(_,v)|v.into_owned())})
    } else {
        json_body(&mut req).await?
    };
    let app = field(&b["application"])?;
    let cfg = match clients(env, app) {
        Err(MISSING) if get => return reply_json(json!({"providers":[]})),
        v => v?,
    };
    check_client(env, &cfg, &req, allowed)?;
    let mut c = Call {
        credential,
        ip,
        ..Default::default()
    };
    if get {
        let mut providers = vec![];
        for name in ["google", "apple"] {
            if cfg[name]["enabled"] == true {
                providers.push(name)
            }
        }
        let links = if c.credential.is_empty() {
            json!({})
        } else {
            c.action = "social-list".into();
            call(env, &c).await?.body
        };
        return reply_json(
            json!({"providers":providers,"links":links,"googleClientId":cfg["google"]["clientId"],"iosClientId":cfg["google"]["iosClientId"],"appleClientId":cfg["apple"]["clientId"],"redirectUri":format!("{}{ROOT}callback/apple",origin(env)?)}),
        );
    }
    // The public resume handle cannot be exchanged without the initiating
    // device secret (native) or the per-origin HttpOnly cookie (browser).
    let native = header(&req, "X-EDaya-Client").as_deref() == Some("native");
    let binding = if action == "unlink" {
        String::new()
    } else if native {
        let secret = field(&b["deviceKey"])?;
        if secret.len() != 43 {
            return Err(INVALID);
        }
        secret.to_owned()
    } else if action == "start" {
        edaya_crypto::token()?
    } else {
        let key = format!("{cookie}_flow");
        header(&req, "Cookie")
            .unwrap_or_default()
            .split(';')
            .filter_map(|v| v.trim().split_once('='))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_owned())
            .ok_or(REAUTH)?
    };
    let purpose = format!(
        "flow:{app}:{native}:{}",
        edaya_identity::services::crypto::sha(&binding)
    );
    if matches!(action, "start" | "unlink") {
        let p = field(&b["provider"])?;
        if !matches!(p, "apple" | "google") || cfg[p]["enabled"] != true {
            return Err(MISSING);
        }
        c.action = if action == "start" {
            "social-begin"
        } else {
            "social-unlink"
        }
        .into();
        c.body =
            json!({"provider":p,"client":app,"link":b["link"]==true,"invitation":b["invitation"]});
        if action == "unlink" || b["link"] == true {
            let ctx = call(
                env,
                &Call {
                    credential: c.credential.clone(),
                    ..command("context", Value::Null)
                },
            )
            .await?;
            c.requires_totp = strong(env, &ctx.body["subject"]).await?;
        }
        if action == "unlink" && p == "apple" {
            c.action = "social-revoke-info".into();
            let record = call(env, &c).await?.body;
            if let Some(token) = record["sealed"].as_str() {
                revoke(env, token).await?
            }
            c.body["expected"] = record["key"].clone();
            c.action = "social-unlink".into();
        }
        let mut result = call(env, &c).await?;
        if action == "start" {
            result.body["transaction"] = json!(
                config(env)
                    .map_err(|_| STORAGE)?
                    .seal(&purpose, field(&result.body["transaction"])?)?
            );
            if !native {
                result.body["_binding"] = json!(binding);
            }
        }
        return Ok(result);
    }
    let tx = config(env)
        .map_err(|_| STORAGE)?
        .open(&purpose, field(&b["transaction"])?)
        .map_err(|_| REAUTH)?;
    c.body = json!({"transaction":tx});
    c.action = "social-context".into();
    let t = call(env, &c).await?.body;
    let p = field(&t["provider"])?;
    if t["client"] != app || (cfg[p]["enabled"] != true && action != "cancel") {
        return Err(REAUTH);
    }
    match action {
        "verify" => {
            if t["state"] != "provider_required" {
                return Err(REAUTH);
            }
            let nonce = field(&t["nonce"])?;

            let ios = native && b["platform"] == "ios";
            let aud = field(&cfg[p]["clientId"])?;
            let mut audience = aud;
            let mut sealed = Value::Null;
            let token = if p == "google" {
                field(&b["idToken"])?.to_owned()
            } else {
                if ios {
                    audience = field(&cfg[p]["iosClientId"])?
                }
                let mut code = field(&b["code"])?.to_owned();
                if native && !ios {
                    let raw = config(env)
                        .map_err(|_| STORAGE)?
                        .open("apple-return", &code)
                        .map_err(|_| REAUTH)?;
                    let data: Value = serde_json::from_str(&raw).map_err(|_| REAUTH)?;
                    if data["app"] != app
                        || data["nonce"] != nonce
                        || data["expires"].as_i64().unwrap_or_default() <= now().timestamp_millis()
                    {
                        return Err(REAUTH);
                    }
                    code = field(&data["code"])?.to_owned();
                }
                let response = exchange(env, audience, &code, !ios).await?;
                if let Some(refresh) = response["refresh_token"].as_str() {
                    sealed = json!(config(env).map_err(|_| STORAGE)?.seal(
                        "apple-revoke",
                        &json!({"client":audience,"refresh":refresh}).to_string()
                    )?);
                }
                field(&response["id_token"])?.to_owned()
            };
            let claims = verify(p, &token, audience, Some(nonce)).await?;
            if let Some(azp) = claims.get("azp")
                && azp != audience
                && !cfg[p]["presenters"]
                    .as_array()
                    .is_some_and(|ids| ids.contains(azp))
            {
                return Err(REAUTH);
            }
            c.action = "social-proof".into();
            c.body = json!({"transaction":tx,"provider":p,"sealed":sealed,"subject":claims["sub"],"nonce":nonce,"email":claims["email"]});
        }
        "contact/start" | "contact/verify" => {
            if t["state"] != "contact_verification_required" {
                return Err(REAUTH);
            }
            if action == "contact/start" && b["resend"] == true {
                if !t["challenge"].is_string() || b["challenge"] != t["challenge"] {
                    return Err(INVALID);
                }
                c.body = json!({"transaction":tx,"kind":t["destination"]["kind"],"value":t["destination"]["value"],"locale":b["locale"]});
                c.action = "social/contact/start".into();
                return flow::execute(&Accounts::new(env), &c).await;
            }
            c.action = format!("social/{action}");
            c.body = json!({"transaction":tx,"kind":b["kind"],"value":b["value"],"challenge":b["challenge"],"code":b["code"],"locale":b["locale"]});
            return flow::execute(&Accounts::new(env), &c).await;
        }
        "registration/complete" | "login" => {
            let registering = action == "registration/complete";
            if registering != (t["state"] == "registration_required") {
                return Err(INVALID);
            }
            if registering
                && link::eligible(env, t["contact"].clone())
                    .await
                    .map_err(|_| STORAGE)?
                    .is_empty()
            {
                return Err(Fault(
                    edaya_identity::domain::FailureKind::Forbidden,
                    "invitation_required",
                ));
            }
            c.terms = Accounts::new(env).terms(&b).await?;
            c.requires_totp = strong(env, &t["accountId"]).await?;
            c.action = "social-login".into();
            c.body = json!({"transaction":tx,"eligible":registering,"accountId":t["accountId"]});
        }
        "resume" => {
            let mut state = json!({"state":t["state"],"provider":p,"email":t["email"],"expiresAt":t["expiresAt"]});
            if let Some(sealed) = t["invitation"].as_str() {
                state["invitation"] = json!(
                    config(env)
                        .map_err(|_| STORAGE)?
                        .open("social-invite", sealed)?
                );
            }
            if t["state"] == "contact_verification_required"
                && t["challengeUntil"]
                    .as_i64()
                    .is_some_and(|v| v > now().timestamp_millis())
            {
                state["challenge"] = t["challenge"].clone();
            }
            if let Some(sealed) = t["factor"].as_str() {
                let factor: Value = serde_json::from_str(
                    &config(env)
                        .map_err(|_| STORAGE)?
                        .open("social-factor", sealed)?,
                )
                .map_err(|_| STORAGE)?;
                state["challenge"] = factor["challenge"].clone();
                state["state"] = factor["state"].clone();
                state["returning"] = t["returning"].clone();
                state["recoveryEligible"] = factor["recoveryEligible"].clone();
            }
            if t["state"] == "school_link_required" && t["selected"].is_string() {
                state["selected"] = t["selected"].clone();
            } else if t["state"] == "school_link_required" {
                state["invitations"] = json!(
                    link::eligible(env, t["contact"].clone())
                        .await
                        .map_err(|_| STORAGE)?
                );
            }
            return reply_json(state);
        }
        "school" => {
            let stage = serde_json::from_value(t["state"].clone()).map_err(|_| MISSING)?;
            let id = field(&b["invitationId"])?;
            let subject = serde_json::from_value(t["accountId"].clone()).map_err(|_| INVALID)?;
            let mut host = Linking {
                env,
                request: &req,
                contact: &t["contact"],
                command: c,
            };
            return match link_school(&mut host, subject, stage, t["selected"].as_str(), id).await? {
                SchoolAcceptance::Accepted => reply_json(json!({"state":"identity_link_required"})),
                SchoolAcceptance::Rejected => Err(INVALID),
                SchoolAcceptance::Indeterminate(fault) => {
                    worker::console_warn!("social.school outcome=indeterminate");
                    Err(fault)
                }
            };
        }
        "link" => {
            c.action = "social-link".into();
            c.requires_totp = strong(env, &t["accountId"]).await?;
            c.body["confirm"] = b["confirm"].clone();
        }
        "cancel" => c.action = "social-cancel".into(),
        _ => return Err(MISSING),
    }
    call(env, &c).await
}
