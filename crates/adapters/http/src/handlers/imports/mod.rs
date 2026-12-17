//! Import requests enter here after session and school policy checks.
//! Only the Worker can send the two unprefixed upload messages.
mod batches;
mod downloads;
mod review;
mod upload;

pub use upload::{MAX_BASE64, decode_upload};

use crate::response::render;
use edaya_school::{
    domain::{Error, Instant, Result, access::authorization::Actor},
    ports::imports::Imports,
    services::{Session, imports as app},
};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(crate) enum Route {
    Authorize,
    Parsed,
    History,
    Create,
    Settings,
    Validate,
    Retry,
    Detail,
    Status,
    Cancel,
    Confirm,
    Candidates,
    Resolve,
    Template,
    Report,
    Export,
}

pub(crate) fn route(method: &str, path: &str) -> Option<Route> {
    use Route::*;
    if method != "POST" {
        return None;
    }
    Some(match path {
        "internal-import-authorization" => Authorize,
        "internal-import-parsed" => Parsed,
        "/core/imports/history" => History,
        "/core/imports/create" => Create,
        "/core/imports/settings" => Settings,
        "/core/imports/validate" => Validate,
        "/core/imports/retry" => Retry,
        "/core/imports/detail" => Detail,
        "/core/imports/status" => Status,
        "/core/imports/cancel" => Cancel,
        "/core/imports/confirm" => Confirm,
        "/core/imports/candidates" => Candidates,
        "/core/imports/resolve" => Resolve,
        "/core/imports/template" => Template,
        "/core/imports/report" => Report,
        "/core/imports/export" => Export,
        _ => return None,
    })
}

impl Route {
    pub(crate) fn handle(
        self,
        repo: &impl Imports,
        s: &Session,
        input: Value,
        at: Instant,
    ) -> Result<Value> {
        use Route::*;
        let a = &s.actor;
        let q = Fields(&input);
        match self {
            Authorize => upload::authorize(repo, a, input, at),
            Parsed => upload::submit(repo, a, input, at),
            History => batches::history(repo, a, q),
            Create => batches::create(repo, a, q, at),
            Settings => batches::settings(repo, a, q, at),
            Validate | Retry => render(app::validate(
                repo,
                a,
                q.batch(&[])?,
                matches!(self, Retry),
                at,
            )?),
            Detail => render(app::detail(repo, a, q.batch(&[])?)?),
            Status => batches::status(repo, a, q.batch(&[])?),
            Cancel => render(app::cancel(repo, a, q.batch(&[])?, at)?),
            Confirm => review::confirm(repo, s, q, at),
            Candidates => review::candidates(repo, a, q),
            Resolve => review::resolve(repo, a, q, at),
            Template => downloads::template(a, q),
            Report => downloads::report(repo, a, q),
            Export => downloads::export(repo, a, q, at),
        }
    }
}

struct Fields<'a>(&'a Value);
impl<'a> Fields<'a> {
    fn check(&self, keys: &[&str]) -> Result<()> {
        self.allow(|key| keys.contains(&key))
    }
    fn allow(&self, valid: impl Fn(&str) -> bool) -> Result<()> {
        if self
            .0
            .as_object()
            .is_none_or(|m| m.keys().any(|k| !valid(k)))
        {
            return Err(Error::Invalid("Invalid import request"));
        }
        Ok(())
    }
    fn batch(&self, extra: &[&str]) -> Result<&'a str> {
        self.allow(|key| key == "batchId" || extra.contains(&key))?;
        self.0["batchId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.encode_utf16().count() <= 100)
            .ok_or(Error::Invalid("Invalid import request"))
    }
    fn string(&self, key: &str) -> Result<&'a str> {
        self.0[key]
            .as_str()
            .ok_or(Error::Invalid("Missing import field"))
    }
    fn optional(&self, key: &str) -> Result<Option<&'a str>> {
        self.0.get(key).map(|_| self.string(key)).transpose()
    }
    fn read<T: DeserializeOwned>(&self, key: &str) -> Result<T> {
        T::deserialize(&self.0[key]).map_err(|_| Error::Invalid("Invalid request body"))
    }
    fn provided<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        self.0.get(key).map(|_| self.read(key)).transpose()
    }
    fn limit<T: DeserializeOwned + Ord + From<u8>>(&self, default: T, max: T) -> Result<T> {
        let n = self.provided("limit")?.unwrap_or(default);
        if n < T::from(1) || n > max {
            return Err(Error::Invalid("Invalid limit"));
        }
        Ok(n)
    }
}
