//! Private commands. Only the provider adapter supplies verified subjects.
//! Legacy provider_link imports have no issuer provenance and cannot authorize a login.
use super::*;

const FLOW: &str = "social_flow";
const INDEX: &str = "external_v1";
const CONFLICT: Fault = Fault(FailureKind::Conflict, "identity_unavailable");
fn provider(b: &Value) -> Result<&str> {
    match text(&b["provider"])? {
        p @ ("google" | "apple") => Ok(p),
        _ => Err(INVALID),
    }
}
impl<S: Store> Service<'_, S> {
    fn social_account(&self, c: &Call) -> Result<Value> {
        let (a, s) = self.session(&c.credential, true)?;
        if !s["secondAt"].is_number()
            && (c.requires_totp
                || self.admin(&a)?
                || self.security(text(&a["id"])?)?["secret"].is_string())
        {
            return Err(REAUTH);
        }
        Ok(a)
    }
    pub(super) fn save_flow(&self, key: &str, t: &Value) -> Result<()> {
        self.save(FLOW, key, t, num(&t["expiresAt"])?)
    }
    pub(super) fn flow(&self, key: &str) -> Result<Value> {
        let t = self.store.get(FLOW, key)?.ok_or(REAUTH)?;
        if num(&t["expiresAt"])? <= self.now {
            return Err(REAUTH);
        }
        Ok(t)
    }
    pub(super) fn verified_contact(&self, key: &str, p: &Value) -> Result<Output> {
        let mut t = self.flow(key)?;
        if t["state"] != "contact_verification_required" || t["challenge"] != p["id"] {
            return Err(REAUTH);
        }
        let owner = self.owner(text(&p["kind"])?, text(&p["value"])?)?;
        let active = match owner {
            Some(id) if self.account(&id)?["status"] != "pending_invitation" => {
                Some(self.active(&id)?["id"].clone())
            }
            _ => None,
        };
        t["contact"] = json!({"kind":p["kind"],"value":p["value"],"until":self.now+300_000});
        t["accountId"] = json!(active);
        t["state"] = json!(if active.is_some() {
            "account_verified"
        } else {
            "registration_required"
        });
        self.save_flow(key, &t)?;
        Ok(Output::body(json!({"state":t["state"]})))
    }
    pub(super) fn bind_flow(&self, p: &Value, id: &str, digest: &str) -> Result<()> {
        if let Some(key) = p["socialFlow"].as_str() {
            let mut t = self.flow(key)?;
            if t["state"] != "authenticating" || t["accountId"] != id {
                return Err(REAUTH);
            }
            if t["returning"] == true {
                return self.store.remove(FLOW, key);
            }
            t["factor"] = Value::Null;
            t["session"] = json!(digest);
            t["state"] = json!(if t["new"] == true {
                "school_link_required"
            } else {
                "identity_link_required"
            });
            self.save_flow(key, &t)?;
        }
        Ok(())
    }
    pub(super) fn social(&self, c: &Call) -> Result<Output> {
        let b = &c.body;
        match c.action.as_str() {
            "social-apple-event" => {
                let key = sha(json!(["https://appleid.apple.com", text(&b["sub"])?]).to_string());
                let at = num(&b["event_time"])?.checked_mul(1000).ok_or(INVALID)?;
                let mark = format!("revoked:{key}");
                if self
                    .store
                    .get(INDEX, &mark)?
                    .and_then(|v| v.as_i64())
                    .is_some_and(|last| last >= at)
                {
                    return Ok(Output::success());
                }
                if let Some(owner) = self.store.get(INDEX, &key)? {
                    let id = text(&owner)?;
                    let slot = format!("v1:{id}:apple");
                    let record = self.store.get(INDEX, &slot)?.ok_or(STORAGE)?;
                    if record["key"] != key {
                        return Err(STORAGE);
                    }
                    if num(&record["linkedAt"])? / 1000 <= at / 1000 {
                        let mut account = self.account(id)?;
                        self.store.remove(INDEX, &slot)?;
                        self.store.remove(INDEX, &key)?;
                        self.invalidate(&mut account, "apple_authorization_revoked")?;
                    }
                }
                self.save(INDEX, &mark, &json!(at), self.now + 604800000)?;
                return Ok(Output::success());
            }
            "social-begin" => {
                let provider = provider(b)?;
                self.quota(&format!("social:{}", c.ip), 40, 600000)?;
                let session = if b["link"] == true {
                    self.social_account(c)?;
                    Some(sha(&c.credential))
                } else {
                    None
                };
                let raw = token(self.config.crypto)?;
                let nonce = token(self.config.crypto)?;
                let invitation = b["invitation"]
                    .as_str()
                    .filter(|s| s.len() <= 512)
                    .map(|s| self.config.seal("social-invite", s))
                    .transpose()?;
                let t = json!({
                    "provider":provider,"nonce":nonce,"session":session,
                    "expiresAt":self.now+900000,"state":"provider_required",
                    "client":b["client"],"invitation":invitation
                });
                self.save_flow(&sha(&raw), &t)?;
                return Ok(Output::body(
                    json!({"transaction":raw,"nonce":nonce,"state":t["state"],"expiresAt":t["expiresAt"]}),
                ));
            }
            "social-list" | "social-unlink" | "social-revoke-info" => {
                let mut a = if c.action == "social-list" {
                    match self.session(&c.credential, false) {
                        Ok((account, session)) if session["teacherScope"].is_null() => account,
                        Ok(_) | Err(REAUTH) => return Ok(Output::body(json!({}))),
                        Err(error) => return Err(error),
                    }
                } else {
                    self.social_account(c)?
                };
                let id = text(&a["id"])?.to_owned();
                let mut links = json!({});
                for name in ["google", "apple"] {
                    let slot = format!("v1:{id}:{name}");
                    if let Some(r) = self.store.get(INDEX, &slot)? {
                        links[name] = json!({"displayEmail":r["email"],"linkedAt":r["linkedAt"]});
                        if c.action != "social-list" && name == provider(b)? {
                            let key = text(&r["key"])?;
                            if self.store.get(INDEX, key)? != Some(json!(id)) {
                                return Err(STORAGE);
                            }
                            if !identifiers(&a)?
                                .iter()
                                .any(|v| v["recoveryEligible"] == true)
                            {
                                return Err(REAUTH);
                            }
                            if c.action == "social-revoke-info" {
                                return Ok(Output::body(
                                    json!({"sealed":r["sealed"],"key":r["key"]}),
                                ));
                            }
                            if name == "apple" && r["key"] != b["expected"] {
                                return Err(CONFLICT);
                            }
                            self.store.remove(INDEX, key)?;
                            self.store.remove(INDEX, &slot)?;
                            self.invalidate(&mut a, "external_unlinked")?;
                            return Ok(Output::logout());
                        }
                    }
                }
                if c.action != "social-list" {
                    return Err(INVALID);
                }
                return Ok(Output::body(links));
            }
            _ => (),
        }
        let key = sha(text(&b["transaction"])?);
        let mut t = self.flow(&key)?;
        if !t["session"].is_null() && t["session"] != sha(&c.credential) {
            return Err(REAUTH);
        }
        if t["session"].is_string() && c.action != "social-cancel" {
            self.session(&c.credential, false)?;
        }
        let name = provider(&t)?.to_owned();
        let state = text(&t["state"])?.to_owned();
        match c.action.as_str() {
            "social-context" => {
                if state == "authenticating" && t["factorUntil"].as_i64().unwrap_or(0) <= self.now {
                    return Err(REAUTH);
                }
                if matches!(state.as_str(), "registration_required" | "account_verified")
                    && num(&t["contact"]["until"])? <= self.now
                {
                    t["state"] = json!("contact_verification_required");
                    t["contact"] = Value::Null;
                    t["accountId"] = Value::Null;
                    self.save_flow(&key, &t)?;
                }
                return Ok(Output::body(t));
            }
            "social-cancel" => {
                self.store.remove(FLOW, &key)?;
                return Ok(Output::success());
            }
            "social-proof" if state == "provider_required" => {
                if b["nonce"] != t["nonce"] || b["provider"] != name {
                    return Err(REAUTH);
                }
                let subject = text(&b["subject"])?;
                let issuer = if name == "google" {
                    "https://accounts.google.com"
                } else {
                    "https://appleid.apple.com"
                };
                let index = sha(json!([issuer, subject]).to_string());
                let owner = self.store.get(INDEX, &index)?;
                t["key"] = json!(index);
                t["email"] = b["email"].clone();
                t["sealed"] = b["sealed"].clone();
                if t["session"].is_string() {
                    let a = self.social_account(c)?;
                    if owner.as_ref().is_some_and(|id| id != &a["id"]) {
                        return Err(CONFLICT);
                    }
                    t["accountId"] = a["id"].clone();
                    t["state"] = json!("identity_link_required");
                } else if let Some(id) = owner {
                    self.active(text(&id)?)?;
                    t["accountId"] = id;
                    t["state"] = json!("linked_login");
                } else {
                    t["state"] = json!("contact_verification_required");
                }
            }
            "social-login"
                if matches!(
                    state.as_str(),
                    "linked_login" | "account_verified" | "registration_required"
                ) =>
            {
                if b["accountId"] != t["accountId"] {
                    return Err(REAUTH);
                }
                let linked = state == "linked_login";
                let account = if linked {
                    if self.store.get(INDEX, text(&t["key"])?)? != Some(t["accountId"].clone()) {
                        return Err(REAUTH);
                    }
                    self.active(text(&t["accountId"])?)?
                } else {
                    let contact = &t["contact"];
                    if num(&contact["until"])? <= self.now {
                        return Err(REAUTH);
                    }
                    let (k, v) = (text(&contact["kind"])?, text(&contact["value"])?);
                    let owner = self.owner(k, v)?;
                    if state == "registration_required" {
                        if !self.config.registration || b["eligible"] != true {
                            return Err(REAUTH);
                        }
                        let mut a = match owner {
                            Some(id) => self.account(&id)?,
                            None => self.new_account(k, v, "pending_invitation")?,
                        };
                        if a["status"] != "pending_invitation" {
                            return Err(CONFLICT);
                        }
                        a["status"] = json!("active");
                        self.put_account(&a)?;
                        self.save("provider", &format!("{k}:{v}"), &a["id"], 0)?;
                        t["new"] = json!(true);
                        a
                    } else {
                        let id = owner.ok_or(REAUTH)?;
                        let current = self.active(&id)?;
                        let recovery = identifiers(&current)?.iter().any(|i| {
                            i["kind"] == k && i["value"] == v && i["recoveryEligible"] == true
                        });
                        if t["accountId"] != id
                            || self
                                .store
                                .get("provider", &format!("{k}:{v}"))?
                                .map_or(!recovery, |p| p != id)
                        {
                            return Err(REAUTH);
                        }
                        self.active(&id)?
                    }
                };
                if linked {
                    let id = text(&account["id"])?;
                    let slot = format!("v1:{id}:{name}");
                    let mut record = self.store.get(INDEX, &slot)?.ok_or(REAUTH)?;
                    if record["key"] != t["key"] {
                        return Err(REAUTH);
                    }
                    if t["sealed"].is_string() {
                        record["sealed"] = t["sealed"].clone()
                    }
                    record["lastUsedAt"] = json!(self.now);
                    self.save(INDEX, &slot, &record, 0)?;
                    self.audit(id, "external_sign_in")?;
                }
                t["accountId"] = account["id"].clone();
                t["state"] = json!("authenticating");
                t["returning"] = json!(linked);
                self.save_flow(&key, &t)?;
                let method = if linked {
                    json!(name)
                } else {
                    t["contact"]["kind"].clone()
                };
                let recovery = !linked
                    && identifiers(&account)?.iter().any(|i| {
                        i["kind"] == t["contact"]["kind"]
                            && i["value"] == t["contact"]["value"]
                            && i["recoveryEligible"] == true
                    });
                let out = self.primary(
                    &account,
                    json!({
                        "method":method,"terms":c.terms,
                        "recoveryEligible":recovery,"socialFlow":key,
                    }),
                    c.requires_totp,
                )?;
                return Ok(out);
            }
            // Keep the exact selection across a lost School reply. Only the
            // verified session can replay this acceptance.
            "social-select-school" if state == "school_link_required" => {
                let selected = text(&b["invitationId"])?;
                if t["selected"].is_string() && t["selected"] != selected {
                    return Err(CONFLICT);
                }
                t["selected"] = json!(selected);
            }
            "social-school"
                if t["selected"].is_string()
                    && t["selected"] == b["invitationId"]
                    && matches!(
                        state.as_str(),
                        "school_link_required" | "identity_link_required"
                    ) =>
            {
                t["state"] = json!("identity_link_required");
            }
            "social-link" if state == "identity_link_required" => {
                let a = self.social_account(c)?;
                let id = text(&a["id"])?;
                if t["accountId"] != id || b["confirm"] != true {
                    return Err(REAUTH);
                }
                let slot = format!("v1:{id}:{name}");
                let index = text(&t["key"])?;
                let started = num(&t["expiresAt"])? - 900000;
                if name == "apple"
                    && self
                        .store
                        .get(INDEX, &format!("revoked:{index}"))?
                        .and_then(|v| v.as_i64())
                        .is_some_and(|at| at / 1000 >= started / 1000)
                {
                    return Err(REAUTH);
                }
                let old = self.store.get(INDEX, &slot)?;
                let owner = self.store.get(INDEX, index)?;
                if old.as_ref().is_some_and(|r| r["key"] != index)
                    || owner.as_ref().is_some_and(|v| v != id)
                {
                    return Err(CONFLICT);
                }
                if old.is_none() {
                    self.save(INDEX, index, &json!(id), 0)?;
                    self.save(
                        INDEX,
                        &slot,
                        &json!({"key":index,"linkedAt":self.now,"email":t["email"],"sealed":t["sealed"]}),
                        0,
                    )?;
                    self.audit(id, "external_linked")?;
                }
                self.store.remove(FLOW, &key)?;
                return Ok(Output::body(json!({"state":"linked"})));
            }
            _ => return Err(INVALID),
        }
        self.save_flow(&key, &t)?;
        Ok(Output::body(json!({"state":t["state"]})))
    }
}
