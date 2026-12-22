use super::*;

pub(super) fn codes(source: &dyn crate::ports::Crypto) -> Result<(Vec<String>, Vec<String>)> {
    let codes = (0..10).map(|_| token(source)).collect::<Result<Vec<_>>>()?;
    let hashes = codes.iter().map(sha).collect();
    Ok((codes, hashes))
}
impl<S: Store> Service<'_, S> {
    pub(super) fn security(&self, id: &str) -> Result<Value> {
        Ok(self.store.get("security", id)?.unwrap_or_default())
    }
    fn pending(&self, a: &Value, mut p: Value, state: &str) -> Result<Output> {
        let key = token(self.config.crypto)?;
        p["version"] = a["securityVersion"].clone();
        p["accountId"] = a["id"].clone();
        p["attempts"] = json!(0);
        p["expiresAt"] = json!(self.now + 300000);
        self.save("pending", &sha(&key), &p, self.now + 300000)?;
        let mut body = json!({"challenge":key,"state":state});
        if let Some(flow_key) = p["socialFlow"].as_str() {
            let mut t = self.flow(flow_key)?;
            if t["state"] != "authenticating" || t["accountId"] != a["id"] {
                return Err(REAUTH);
            }
            body["recoveryEligible"] =
                json!(p["recoveryEligible"] == true && state == "totp_required");
            t["factorUntil"] = p["expiresAt"].clone();
            t["factor"] = json!(self.config.seal("social-factor", &body.to_string())?);
            self.save_flow(flow_key, &t)?;
        }
        Ok(Output::body(body))
    }
    pub(super) fn primary(&self, a: &Value, mut p: Value, required: bool) -> Result<Output> {
        p["primaryAt"] = json!(self.now);
        if self.security(text(&a["id"])?)?["secret"].is_string() {
            self.pending(a, p, "totp_required")
        } else if required || self.admin(a)? {
            if p["teacherScope"].is_object() {
                return Err(REAUTH);
            }
            self.pending(a, p, "enrollment_required")
        } else {
            self.complete(a, &p, false)
        }
    }
    pub(super) fn security_action(&self, c: &Call) -> Result<Output> {
        let b = &c.body;
        let action = c.action.as_str();
        if action == "security" || action == "totp/disable" || action.starts_with("identifiers/") {
            let (mut a, s) = self.session(&c.credential, action != "security")?;
            let id = text(&a["id"])?.to_owned();
            let enabled = self.security(&id)?["secret"].is_string();
            let required = self.admin(&a)? || c.requires_totp;
            if action == "security" {
                return Ok(Output::body(
                    json!({"totpEnabled":enabled,"totpRequired":required}),
                ));
            }
            if enabled && s["secondAt"].is_null() {
                return Err(REAUTH);
            }
            if action == "totp/disable" {
                if required {
                    return Err(Fault(FailureKind::Forbidden, "totp_required"));
                }
                self.store.remove("security", &id)?;
                self.invalidate(&mut a, "totp_disabled")?;
                return Ok(Output::logout());
            }
            let key = text(&b["identifierId"])?;
            let ids = a["identifiers"].as_array_mut().ok_or(STORAGE)?;
            let item = ids
                .iter()
                .find(|v| v["id"] == key)
                .cloned()
                .ok_or(Fault(FailureKind::Missing, "identifier_not_found"))?;
            if action.ends_with("/messaging-primary") {
                for i in ids.iter_mut().filter(|i| i["kind"] == item["kind"]) {
                    i["messagingPrimary"] = json!(i["id"] == key)
                }
                self.put_account(&a)?;
                return Ok(Output::success());
            }
            ids.retain(|v| v["id"] != key);
            if !ids.iter().any(|v| v["recoveryEligible"] == true) {
                return Err(bad("recovery_identifier_required"));
            }
            let index = format!("{}:{}", text(&item["kind"])?, text(&item["value"])?);
            self.store.remove("identifier", &index)?;
            self.store.remove("provider", &index)?;
            self.invalidate(&mut a, "identifier_unlinked")?;
            return Ok(Output::logout());
        }
        let challenge = if action == "totp/enroll" && b["challenge"].is_null() {
            let (a, s) = self.session(&c.credential, true)?;
            if self.security(text(&a["id"])?)?["secret"].is_string() {
                return Err(Fault(FailureKind::Conflict, "totp_already_enabled"));
            }
            let pending = self.pending(
                &a,
                json!({"method":s["method"],"primaryAt":s["primaryAt"]}),
                "enrollment_required",
            )?;
            text(&pending.body["challenge"])?.to_owned()
        } else {
            text(&b["challenge"])?.to_owned()
        };
        let key = sha(&challenge);
        let mut p = self.store.get("pending", &key)?.ok_or(REAUTH)?;
        let id = text(&p["accountId"])?.to_owned();
        let mut a = self.active(&id)?;
        let expires = num(&p["expiresAt"])?;
        if expires <= self.now || p["version"] != a["securityVersion"] {
            return Err(REAUTH);
        }
        let mut sec = self.security(&id)?;
        let replacing = p["replacing"] == true;
        let attempts = num(&p["attempts"])?;
        if attempts >= 5 {
            return Err(EXHAUSTED);
        }
        if action == "totp/enroll" || action == "totp/confirm" {
            if sec["secret"].is_string() && !replacing {
                return Err(Fault(FailureKind::Conflict, "totp_already_enabled"));
            }
            if p["teacherScope"].is_object() {
                return Err(REAUTH);
            }
            if action == "totp/enroll" {
                if p["enrollment"].is_null() {
                    p["enrollment"] = json!(
                        self.config
                            .seal("totp", &crypto::authenticator_secret(self.config.crypto)?)?
                    );
                    self.save("pending", &key, &p, expires)?;
                }
                let secret = self.config.open("totp", text(&p["enrollment"])?)?;
                let label =
                    percent_encoding::utf8_percent_encode(&id, percent_encoding::NON_ALPHANUMERIC);
                return Ok(Output::body(
                    json!({"state":"enrollment_required","challenge":challenge,"secret":secret,
                    "uri":format!("otpauth://totp/EDAYA:{label}?secret={secret}&issuer=EDAYA&algorithm=SHA1&digits=6&period=30")}),
                ));
            }
        }
        let code = text(&b["code"])?;
        p["attempts"] = json!(attempts + 1);
        self.save("pending", &key, &p, expires)?;
        if action == "recovery" {
            if p["recoveryEligible"] != true || replacing || !sec["secret"].is_string() {
                return Err(Fault(FailureKind::Forbidden, "recovery_unavailable"));
            }
            let digest = sha(code);
            let hashes = sec["recoveryHashes"].as_array_mut().ok_or(INVALID_CODE)?;
            if !hashes.iter().any(|h| h == &digest) {
                return Err(INVALID_CODE);
            }
            hashes.retain(|h| h != &digest);
            self.save("security", &id, &sec, 0)?;
            self.store.remove("pending", &key)?;
            self.invalidate(&mut a, "recovery_started")?;
            p["replacing"] = json!(true);
            return self.pending(&a, p, "enrollment_required");
        }
        let enrolling = action == "totp/confirm";
        if !enrolling && replacing {
            return Err(REAUTH);
        }
        let sealed = if enrolling {
            &p["enrollment"]
        } else {
            &sec["secret"]
        };
        let last = if enrolling {
            -1
        } else {
            sec["lastStep"].as_i64().unwrap_or(-1)
        };
        let step = crypto::verify_totp(
            &self.config.open("totp", text(sealed)?)?,
            code,
            self.now,
            last,
        )?;
        self.store.remove("pending", &key)?;
        let mut recovery = None;
        if enrolling {
            let (plain, hashes) = codes(self.config.crypto)?;
            recovery = Some(plain);
            sec = json!({"secret":sealed,"recoveryHashes":hashes});
            self.invalidate(&mut a, "totp_enrolled")?;
        }
        sec["lastStep"] = json!(step);
        self.save("security", &id, &sec, 0)?;
        let mut result = self.complete(&a, &p, true)?;
        if let Some(codes) = recovery {
            result.body["recoveryCodes"] = json!(codes)
        }
        Ok(result)
    }
}
