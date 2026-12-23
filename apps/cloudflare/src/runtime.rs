//! Cloudflare entrypoints and shared Worker bindings.

use edaya_crypto::bearer::Jwks;
use edaya_http::{SchoolRequest, platform::PlatformRequest};
use edaya_school::domain::{self as domain, ActorId, Error, Instant, SchoolId, YearId};
use edaya_sqlite::{Sql, Store};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;
use worker::{
    Context, DurableObject, Env, Method, Request, RequestInit, Response, Result, State,
    durable_object, event,
};

mod access;
mod accounts;
mod annual;
mod conversation;
#[cfg(feature = "staging-seed")]
mod demo;
mod dispatch;
mod documents;
mod files;
mod identity;
mod imports;
mod invitation;
mod jobs;
mod link;
mod messaging;
mod notifications;
mod onboarding;
mod partition;
mod platform;
use edaya_sqlite::partition::{Key, Owner};
pub use partition::{
    Conversation, DeliveryLimiter, Identifier, SchoolAnalytics, SchoolFinance, SchoolNotifications,
    SchoolYear,
};
mod projection;
mod providers;
mod remote;
mod routing;
mod school;
mod support;
mod terms;
mod timetable;
mod whatsapp;

use edaya_sqlite_do::Driver;
pub use identity::Account;
pub use platform::Platform;
pub use school::School;

fn paused(env: &Env, flag: &str) -> bool {
    env.var(flag).is_ok_and(|v| v.to_string() == "true")
}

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

async fn internal(stub: worker::Stub, payload: String) -> Result<Response> {
    internal_at(stub, "/dispatch", payload).await
}

async fn internal_at(stub: worker::Stub, path: &str, payload: String) -> Result<Response> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(payload.into()));
    stub.fetch_with_request(Request::new_with_init(
        &format!("https://edaya.internal{path}"),
        &init,
    )?)
    .await
}

#[event(fetch)]
pub async fn main(req: Request, env: Env, _ctx: Context) -> Result<Response> {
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
    } else if paused(&env, "PAUSE_API")
        && !(req.method() == Method::Get
            && matches!(
                req.path().as_str(),
                "/reference" | "/auth/edaya/methods" | "/.well-known/jwks.json"
            ))
    {
        // Only the three public discovery GETs used by release verification
        // may pass during cutover. Never admit a login or business request.
        reply(Err(Error::Storage))?.with_status(503)
    } else if req.path() == "/auth/edaya/whatsapp/webhook" {
        whatsapp::http(&env, req).await?
    } else if req.path().starts_with("/auth/edaya/")
        || req.path() == "/.well-known/jwks.json"
        || req.path().starts_with("/public/invitation-claims/")
    {
        identity::http(&env, req, origin.as_deref().filter(|_| allowed)).await?
    } else {
        match routing::route(req, &env).await {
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

#[event(scheduled)]
pub async fn drain(_event: worker::ScheduledEvent, env: Env, _ctx: worker::ScheduleContext) {
    if paused(&env, "PAUSE_SCHEDULER") || paused(&env, "PAUSE_JOBS") {
        return;
    }
    use edaya_application::jobs::{Recovery::*, recover};
    let failures = recover(providers::available(&env), async |task| match task {
        Identity => identity::maintain(&env).await,
        Ownership => invitation::resume(&env).await,
        Invitations => dispatch::call(&env, None, dispatch::RECOVER, ())
            .await
            .map(|_| ()),
    })
    .await;
    for task in failures {
        worker::console_error!("{:?} recovery interrupted", task);
    }
}

#[event(queue)]
pub async fn dispatch_jobs(
    batch: worker::MessageBatch<Value>,
    env: Env,
    _ctx: Context,
) -> Result<()> {
    dispatch::consume(batch, env).await
}

async fn transact(
    state: &State,
    operation: impl FnOnce(Driver) -> domain::Result<Value> + 'static,
) -> Result<Response> {
    reply(edaya_sqlite_do::transaction(state, operation).await)
}
