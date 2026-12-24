//! A command runs in one transaction. The host commits failed proof counters
//! before submitting any outbound delivery.
use crate::{domain::*, ports::Store};
use serde_json::{Value, json};

mod claims;
pub mod crypto;
mod login;
mod private;
mod second_factor;
mod social;
mod types;

use crypto::{sha, token};
pub use types::{Call, Config, Output};

fn text(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(INVALID)
}
fn num(v: &Value) -> Result<i64> {
    v.as_i64().ok_or(INVALID)
}
fn iso(now: i64) -> Result<String> {
    Ok(chrono::DateTime::from_timestamp_millis(now)
        .ok_or(STORAGE)?
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub struct Service<'a, S> {
    pub config: &'a Config,
    pub store: &'a S,
    pub now: i64,
}

impl<S: Store> Service<'_, S> {
    fn save(&self, kind: &str, key: &str, value: &Value, expires: i64) -> Result<()> {
        self.store.put(kind, key, value, expires)
    }
    fn account(&self, id: &str) -> Result<Value> {
        self.store.get("account", id)?.ok_or(REAUTH)
    }
    fn active(&self, id: &str) -> Result<Value> {
        let a = self.account(id)?;
        if a["status"] != "active" {
            return Err(Fault(FailureKind::Forbidden, "account_disabled"));
        }
        Ok(a)
    }
    fn owner(&self, kind: &str, value: &str) -> Result<Option<String>> {
        self.store
            .get("identifier", &format!("{kind}:{value}"))?
            .map(|id| text(&id).map(str::to_owned))
            .transpose()
    }
    fn put_account(&self, account: &Value) -> Result<()> {
        let id = text(&account["id"])?;
        for item in identifiers(account)? {
            let (kind, value) = (text(&item["kind"])?, text(&item["value"])?);
            if self.owner(kind, value)?.is_some_and(|old| old != id) {
                return Err(STORAGE);
            }
            self.save("identifier", &format!("{kind}:{value}"), &json!(id), 0)?;
        }
        self.save("account", id, account, 0)
    }
    fn audit(&self, id: &str, event: &str) -> Result<()> {
        self.save(
            "audit",
            &token(self.config.crypto)?,
            &json!({"accountId":id,"event":event,"createdAt":self.now}),
            0,
        )
    }
    fn invalidate(&self, a: &mut Value, event: &str) -> Result<()> {
        a["securityVersion"] = json!(num(&a["securityVersion"])? + 1);
        self.put_account(a)?;
        self.audit(text(&a["id"])?, event)
    }
    fn quota(&self, key: &str, max: i64, ms: i64) -> Result<()> {
        let k = sha(key);
        let prev = self.store.get("rate", &k)?.unwrap_or_default();
        let (at, total) = if prev["until"].as_i64().is_some_and(|at| at > self.now) {
            (num(&prev["until"])?, num(&prev["count"])?)
        } else {
            (self.now + ms, 0)
        };
        if total >= max {
            return Err(Fault(FailureKind::RateLimited, "rate_limited"));
        }
        self.save("rate", &k, &json!({"until":at,"count":total+1}), at)
    }
    fn session(&self, credential: &str, recent: bool) -> Result<(Value, Value)> {
        if credential.is_empty() {
            return Err(REAUTH);
        }
        let s = self.store.get("session", &sha(credential))?.ok_or(REAUTH)?;
        // Pre-cutover sessions have no issuer. Only a fresh sign-in can bind
        // this account to the canonical API, including native renewals.
        if s["issuer"] != self.config.origin {
            return Err(REAUTH);
        }
        let a = self.active(text(&s["accountId"])?).map_err(|_| REAUTH)?;
        session::validate(&s, &a, self.now, recent)?;
        Ok((a, s))
    }
    fn snapshot(&self, a: &Value, s: &Value) -> Result<Value> {
        let email = typed(a, "email");
        let phone = typed(a, "phone");
        Ok(
            json!({"account":a,"user":{"id":a["id"],"accountId":a["id"],"name":a["name"],"email":email,"phone":phone,"emailVerified":email.is_some(),"phoneVerified":phone.is_some(),"createdAt":iso(num(&a["createdAt"])?)?},"session":{"id":s["id"],"userId":a["id"],"accountId":a["id"],"createdAt":iso(num(&s["primaryAt"])?)?,"expiresAt":iso(num(&s["expiresAt"])?)?,"secondFactorAt":s["secondAt"].as_i64().map(iso).transpose()?}}),
        )
    }
    fn admin(&self, a: &Value) -> Result<bool> {
        #[cfg(feature = "local-fixtures")]
        if self
            .config
            .fixture_mfa_subjects
            .as_ref()
            .is_some_and(|ids| ids.iter().any(|id| a["id"] == *id))
        {
            return Ok(true);
        }
        Ok(self.config.privileged_totp
            && identifiers(a)?.iter().any(|v| {
                v["kind"] == "email" && self.config.admin_emails.iter().any(|e| v["value"] == *e)
            }))
    }
    fn complete(&self, a: &Value, p: &Value, second: bool) -> Result<Output> {
        let id = text(&a["id"])?;
        let credential = token(self.config.crypto)?;
        let digest = sha(&credential);
        let sid = token(self.config.crypto)?;
        let expiry = self.now + 7 * 86400000;
        let s = json!({"issuer":self.config.origin,"accountId":id,"id":sid,"version":a["securityVersion"],"method":p["method"],"primaryAt":p["primaryAt"],"secondAt":second.then_some(self.now),"teacherScope":p["teacherScope"],"expiresAt":expiry});
        if p["terms"].is_object() {
            self.save(
                "terms",
                &format!("{id}:{}", text(&p["terms"]["version"])?),
                &json!({"accountId":id,"acceptedAt":self.now,"terms":p["terms"]}),
                0,
            )?
        }
        self.bind_flow(p, id, &digest)?;
        self.save("session", &digest, &s, expiry)?;
        self.save("sid", &sid, &json!(digest), expiry)?;
        let mut body = self.snapshot(a, &s)?;
        body["state"] = json!("complete");
        Ok(Output {
            credential: Some(credential),
            ..Output::body(body)
        })
    }
    pub fn run(&self, c: &Call) -> Result<Output> {
        if self.config.secret.len() < 32 || self.config.origin.is_empty() {
            return Err(STORAGE);
        }
        let b = &c.body;
        let auth = || {
            let (a, s) = self.session(&c.credential, false)?;
            if (c.requires_totp
                || self.admin(&a)?
                || self.security(text(&a["id"])?)?["secret"].is_string())
                && !s["secondAt"].is_number()
            {
                return Err(REAUTH);
            }
            Ok((a, s))
        };
        match c.action.as_str() {
            action if action.starts_with("social-") => self.social(c),
            "social/contact/start"
            | "social/contact/verify"
            | "otp/start"
            | "identifiers/start"
            | "otp/resend"
            | "otp/status"
            | "otp/verify"
            | "registration/complete"
            | "teacher-code" => self.login(c),
            "session" => {
                let (a, s) = auth()?;
                Ok(Output::body(self.snapshot(&a, &s)?))
            }
            "access-token" => {
                let (a, s) = auth()?;
                Ok(Output::body(self.issue(&a, &s, text(&b["resource"])?)?))
            }
            "sign-out" | "sign-out-all" => {
                let (mut a, s) = auth()?;
                if c.action == "sign-out-all" {
                    self.invalidate(&mut a, "all_sessions_revoked")?
                }
                self.store.remove("session", &sha(&c.credential))?;
                self.store.remove("sid", text(&s["id"])?)?;
                Ok(Output::logout())
            }
            "security"
            | "totp/enroll"
            | "totp/verify"
            | "totp/confirm"
            | "totp/disable"
            | "recovery"
            | "identifiers/messaging-primary"
            | "identifiers/unlink" => self.security_action(c),
            "notification-language" | "notification-language/select" => {
                let (a, _) = auth()?;
                let id = text(&a["id"])?;
                let mut language = self
                    .store
                    .get("language", id)?
                    .unwrap_or(json!({"locale":null,"version":0}));
                let mut projection = None;
                if c.action.ends_with("/select") {
                    if !b
                        .get("locale")
                        .is_some_and(|l| l.is_null() || l == "en" || l == "fr")
                    {
                        return Err(INVALID);
                    }
                    language = json!({"locale":b["locale"],"accountId":id,"version":num(&language["version"])?+1});
                    self.save("language", id, &language, 0)?;
                    self.save("outbox", &format!("language:{id}"), &language, 0)?;
                    projection = Some(language.clone());
                }
                Ok(Output {
                    projection,
                    ..Output::body(json!({"locale":language["locale"]}))
                })
            }
            _ => self.private(c),
        }
    }
}

/// The outer result is the transaction decision. An invalid proof still
/// commits attempt counters. Storage errors roll back the transaction.
pub fn transaction_outcome<T>(result: Result<T>) -> Result<Result<T>> {
    if matches!(result, Err(STORAGE)) {
        return Err(STORAGE);
    }
    Ok(result)
}
