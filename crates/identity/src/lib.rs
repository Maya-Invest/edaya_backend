#![forbid(unsafe_code)]
//! Account use cases. The host runs a command in one transaction, commits
//! failed proof counters, and only then submits any outbound delivery.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
mod claims;
pub mod crypto;
mod login;
mod private;
mod second;
pub mod snapshot;
use crypto::{sha, token};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Fault(pub u16, pub &'static str);
pub type Result<T> = std::result::Result<T, Fault>;
pub const STORAGE: Fault = Fault(503, "authentication_unavailable");
pub const REAUTH: Fault = Fault(401, "reauthentication_required");
const INVALID_CODE: Fault = Fault(400, "invalid_code");
const EXHAUSTED: Fault = Fault(429, "attempts_exhausted");
const INVALID: Fault = Fault(400, "invalid_request");
const fn bad(code: &'static str) -> Fault {
    Fault(400, code)
}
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
fn identifiers(a: &Value) -> Result<&Vec<Value>> {
    a["identifiers"].as_array().ok_or(STORAGE)
}
fn typed(v: &Value, kind: &str) -> Option<String> {
    let ids = v["identifiers"].as_array()?;
    ids.iter()
        .filter(|id| id["kind"] == kind)
        .max_by_key(|id| id["messagingPrimary"] == true)?
        .get("value")?
        .as_str()
        .map(str::to_owned)
}
pub trait Store {
    fn get(&self, kind: &str, key: &str) -> Result<Option<Value>>;
    fn put(&self, kind: &str, key: &str, value: &Value, expires: i64) -> Result<()>;
    fn remove(&self, kind: &str, key: &str) -> Result<()>;
    fn sessions(&self, account: &str, now: i64) -> Result<usize>;
}
pub struct Config {
    pub origin: String,
    pub secret: String,
    pub keys: BTreeMap<String, String>,
    pub version: String,
    pub registration: bool,
    #[cfg(feature = "local-fixtures")]
    pub fixture_mfa_subjects: Option<Vec<String>>,
    pub whatsapp: bool,
    pub privileged_totp: bool,
    pub admin_emails: Vec<String>,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Call {
    pub action: String,
    pub body: Value,
    #[serde(default)]
    pub credential: String,
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub terms: Value,
    #[serde(default)]
    pub requires_totp: bool,
    #[serde(default)]
    pub teacher_eligible: bool,
}
#[derive(Serialize, Deserialize, Default)]
pub struct Output {
    pub body: Value,
    pub credential: Option<String>,
    pub delivery: Option<Value>,
    pub projection: Option<Value>,
}
impl Output {
    fn body(body: Value) -> Self {
        Self {
            body,
            ..Default::default()
        }
    }
    fn success() -> Self {
        Self::body(json!({"success":true}))
    }
    fn logout() -> Self {
        Self {
            credential: Some(String::new()),
            ..Self::success()
        }
    }
}
pub struct Service<'a, S> {
    pub config: &'a Config,
    pub store: &'a S,
    pub now: i64,
}
fn normalize(kind: &str, value: &str) -> Result<String> {
    let v = value.trim().to_lowercase();
    if v.len() > 254 || v.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad("invalid_identifier"));
    }
    match kind {
        "email"
            if v.split_once('@').is_some_and(|(l, r)| {
                !l.is_empty()
                    && r.contains('.')
                    && !r.contains('@')
                    && !r.starts_with('.')
                    && !r.ends_with('.')
            }) =>
        {
            Ok(v)
        }
        "phone"
            if v.len() == 14
                && ["+22501", "+22505", "+22507"]
                    .iter()
                    .any(|p| v.starts_with(p))
                && v[1..].bytes().all(|b| b.is_ascii_digit()) =>
        {
            Ok(v)
        }
        "phone" if !v.starts_with("+225") => Err(bad("phone_country_unsupported")),
        _ => Err(bad("invalid_identifier")),
    }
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
            return Err(Fault(403, "account_disabled"));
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
            &token()?,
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
            return Err(Fault(429, "rate_limited"));
        }
        self.save("rate", &k, &json!({"until":at,"count":total+1}), at)
    }
    fn session(&self, credential: &str, recent: bool) -> Result<(Value, Value)> {
        if credential.is_empty() {
            return Err(REAUTH);
        }
        let s = self.store.get("session", &sha(credential))?.ok_or(REAUTH)?;
        let a = self.active(text(&s["accountId"])?).map_err(|_| REAUTH)?;
        if s["version"] != a["securityVersion"]
            || num(&s["expiresAt"])? <= self.now
            || (recent
                && (s["teacherScope"].is_object() || self.now - num(&s["primaryAt"])? > 300000))
        {
            return Err(REAUTH);
        }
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
        let credential = token()?;
        let digest = sha(&credential);
        let sid = token()?;
        let expiry = self.now + 7 * 86400000;
        let s = json!({"accountId":id,"id":sid,"version":a["securityVersion"],"method":p["method"],"primaryAt":p["primaryAt"],"secondAt":second.then_some(self.now),"teacherScope":p["teacherScope"],"expiresAt":expiry});
        if p["terms"].is_object() {
            self.save(
                "terms",
                &format!("{id}:{}", text(&p["terms"]["version"])?),
                &json!({"accountId":id,"acceptedAt":self.now,"terms":p["terms"]}),
                0,
            )?
        }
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
            "otp/start"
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

pub fn error_code(code: &str) -> Option<&'static str> {
    [
        "account_command_conflict",
        "account_disabled",
        "active_account_required",
        "attempts_exhausted",
        "authentication_unavailable",
        "authenticator_required",
        "channel_unavailable",
        "continuity_proof_required",
        "delivery_unavailable",
        "identifier_not_found",
        "identifier_unavailable",
        "invalid_code",
        "invalid_identifier",
        "invalid_invitation",
        "invalid_registration",
        "invalid_request",
        "invalid_resource",
        "invitation_account_mismatch",
        "not_found",
        "phone_country_unsupported",
        "rate_limited",
        "reauthentication_required",
        "recovery_identifier_required",
        "recovery_unavailable",
        "registration_disabled",
        "request_conflict",
        "resend_too_soon",
        "standard_sign_in_required",
        "totp_already_enabled",
        "totp_required",
    ]
    .into_iter()
    .find(|v| *v == code)
}
