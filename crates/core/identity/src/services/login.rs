use super::*;

impl<S: Store> Service<'_, S> {
    pub(super) fn new_account(&self, k: &str, v: &str, status: &str) -> Result<Value> {
        Ok(
            json!({"id":token(self.config.crypto)?,"name":"","status":status,"securityVersion":0,"createdAt":self.now,
            "identifiers":[{"id":token(self.config.crypto)?,"kind":k,"value":v,"verifiedAt":self.now,"messagingPrimary":true,"recoveryEligible":true}]}),
        )
    }
    fn status(&self, p: &Value) -> Result<Output> {
        let mut state = text(&p["state"])?;
        if state == "pending" && num(&p["expiresAt"])? <= self.now {
            state = "expired"
        }
        let next = num(&p["nextResendAt"])?;
        let replaceable = matches!(state, "pending" | "expired");
        Ok(Output::body(
            json!({"state":"primary_required","challenge":p["id"],"lifecycle":state,
            "channel":p["channel"],"delivery":p["delivery"],"serverNow":self.now,"expiresAt":p["expiresAt"],
            "nextResendAt":next,"alternatives":[],"actions":{"sms":false,"resend":replaceable}}),
        ))
    }
    fn challenge(&self, id: &str, c: &Call) -> Result<Value> {
        let p = self.store.get("otp", id)?.ok_or(INVALID_CODE)?;
        if !p["link"].is_null() {
            if sha(&c.credential) != p["link"] {
                return Err(REAUTH);
            }
            self.session(&c.credential, true)?;
        }
        Ok(p)
    }
    fn start(&self, c: &Call) -> Result<Output> {
        let b = &c.body;
        let resend = c.action == "otp/resend";
        let fingerprint = sha(json!([c.action, b, sha(&c.credential)]).to_string());
        let request = b.get("requestId").map(text).transpose()?;
        if resend && request.is_none() {
            return Err(INVALID);
        }
        if let Some(key) = request
            && let Some(r) = self.store.get("request", key)?
        {
            if r["fingerprint"] != fingerprint {
                return Err(Fault(FailureKind::Conflict, "request_conflict"));
            }
            return self.status(&self.challenge(text(&r["id"])?, c)?);
        }
        let mut p = if resend {
            let old = self.challenge(text(&b["challenge"])?, c)?;
            if !matches!(old["state"].as_str(), Some("pending" | "expired")) {
                return Err(INVALID_CODE);
            }
            if b["action"] != "resend" || old["channel"] == "sms" {
                return Err(bad("channel_unavailable"));
            }
            old
        } else {
            let k = text(&b["kind"])?;
            let v = normalize(k, text(&b["value"])?)?;
            let channel = if k == "email" {
                "email"
            } else if self.config.whatsapp {
                "whatsapp"
            } else {
                return Err(bad("channel_unavailable"));
            };
            if b.get("channel").is_some_and(|s| s != channel) {
                return Err(bad("channel_unavailable"));
            }
            let link = if c.action == "identifiers/start" {
                self.session(&c.credential, true)?;
                Some(sha(&c.credential))
            } else {
                None
            };
            json!({"kind":k,"value":v,"channel":channel,"locale":b["locale"].as_str().unwrap_or("fr"),
                "terms":c.terms,"recoveryEligible":b["recoveryEligible"]==true,"link":link,"attempts":0})
        };
        // The disposable app suites sign the same test accounts in repeatedly.
        #[cfg(feature = "local-fixtures")]
        let fixture = self.config.fixture_mfa_subjects.is_some();
        #[cfg(not(feature = "local-fixtures"))]
        let fixture = false;
        let phone = p["kind"] == "phone";
        let destination = sha(json!([
            p["kind"],
            p["value"],
            if phone { &Value::Null } else { &p["link"] }
        ])
        .to_string());
        let mut cooldown = 60_000;
        if phone {
            let last = self
                .store
                .get("cooldown", &destination)?
                .unwrap_or_default();
            if last["next"].as_i64().is_some_and(|next| self.now < next) {
                return Err(Fault(FailureKind::RateLimited, "resend_too_soon"));
            }
            if last["at"]
                .as_i64()
                .is_some_and(|at| self.now - at < 3_600_000)
            {
                cooldown = if last["delay"] == 60_000 {
                    120_000
                } else {
                    300_000
                };
            }
        }
        let old = self.store.get("latest", &destination)?;
        let previous = if let Some(old) = old {
            self.store.get("otp", text(&old)?)?
        } else {
            None
        };
        if let Some(old) = &previous {
            if resend && p["id"] != old["id"] {
                return Err(INVALID_CODE);
            }
            if (resend || !fixture || p["kind"] != "email") && num(&old["nextResendAt"])? > self.now
            {
                return Err(Fault(FailureKind::RateLimited, "resend_too_soon"));
            }
            if num(&old["expiresAt"])? > self.now {
                if old["state"] == "exhausted" {
                    return Err(EXHAUSTED);
                }
                if old["state"] == "pending" {
                    p["attempts"] = old["attempts"].clone()
                }
            }
        }
        self.quota(
            &format!("ip:{}", c.ip),
            if fixture { 10000 } else { 20 },
            600000,
        )?;
        self.quota(
            &format!("destination:{}", p["value"]),
            if fixture { 10000 } else { 5 },
            3600000,
        )?;
        if let Some(mut old) = previous {
            old["state"] = json!("superseded");
            self.save("otp", text(&old["id"])?, &old, self.now + 600000)?;
        }
        let id = token(self.config.crypto)?;
        if c.action == "social/contact/start" {
            let key = sha(text(&b["transaction"])?);
            let mut flow = self.flow(&key)?;
            if flow["state"] != "contact_verification_required" {
                return Err(REAUTH);
            }
            flow["challenge"] = json!(id);
            flow["destination"] = json!({"kind":p["kind"],"value":p["value"]});
            flow["challengeUntil"] = json!(self.now + 300000);
            self.save_flow(&key, &flow)?;
            p["social"] = json!(key);
        }
        let expiry = self.now + 300000;
        p["id"] = json!(id);
        p["expiresAt"] = json!(expiry);
        p["nextResendAt"] = json!(self.now + cooldown);
        if phone {
            self.save(
                "cooldown",
                &destination,
                &json!({"at":self.now,"delay":cooldown,"next":p["nextResendAt"]}),
                self.now + 3_600_000,
            )?;
        }
        // A resend copies the previous challenge. Never inherit its code or dispatch right.
        p.as_object_mut().ok_or(STORAGE)?.remove("dispatch");
        let delivery = if c.defer_otp {
            p["digest"] = Value::Null;
            None
        } else {
            Some(self.issue_code(&mut p)?)
        };
        p["delivery"] = json!("pending");
        p["state"] = json!("pending");
        self.save("otp", &id, &p, expiry + 600000)?;
        self.save("latest", &destination, &json!(id), expiry + 600000)?;
        if let Some(key) = request {
            self.save(
                "request",
                key,
                &json!({"id":id,"fingerprint":fingerprint}),
                expiry,
            )?
        }
        Ok(Output {
            delivery,
            ..self.status(&p)?
        })
    }
    fn issue_code(&self, p: &mut Value) -> Result<Value> {
        let id = text(&p["id"])?;
        let code = crypto::code(self.config.crypto)?;
        p["digest"] = json!(self.config.digest(&format!("otp:{id}:{code}")));
        Ok(
            json!({"purpose":"otp","channel":p["channel"],"challenge":p["id"],"code":code,
            "kind":p["kind"],"destination":p["value"],"locale":p["locale"]}),
        )
    }
    /// Run under the challenge owner's transaction. Only the winner receives a
    /// code. From this commit onward a failed response could mask a real send.
    pub fn claim_otp(&self, id: &str, transaction: &str) -> Result<Output> {
        let mut p = self.store.get("otp", id)?.ok_or(STORAGE)?;
        let status = self.status(&p)?;
        if status.body["lifecycle"] != "pending"
            || p["delivery"] != "pending"
            || p["dispatch"]["transaction"] != transaction
            || !p["digest"].is_null()
        {
            return Ok(status);
        }
        let delivery = self.issue_code(&mut p)?;
        p.as_object_mut().ok_or(STORAGE)?.remove("dispatch");
        p["delivery"] = json!("uncertain");
        self.save("otp", id, &p, num(&p["expiresAt"])? + 600000)?;
        Ok(Output {
            delivery: Some(delivery),
            ..self.status(&p)?
        })
    }
    pub(super) fn login(&self, c: &Call) -> Result<Output> {
        let b = &c.body;
        match c.action.as_str() {
            "social/contact/start" | "identifiers/start" | "otp/start" | "otp/resend" => {
                return self.start(c);
            }
            "teacher-code" => {
                let target = self.teacher(text(&b["code"])?)?;
                if !c.teacher_eligible || target != b["checkedTarget"] {
                    return Err(INVALID_CODE);
                }
                let a = self.active(text(&target["accountId"])?)?;
                return self.primary(&a,json!({"method":"teacher_code","teacherScope":{"teacherId":target["teacherId"],"schoolId":target["schoolId"]},"recoveryEligible":false,"terms":c.terms}),c.requires_totp);
            }
            _ => (),
        }
        let id = text(&b["challenge"])?;
        let mut p = self.challenge(id, c)?;
        if c.action == "otp/status" {
            return self.status(&p);
        }
        if c.action == "delivery" {
            p["delivery"] = b["status"].clone();
            self.save("otp", id, &p, num(&p["expiresAt"])? + 600000)?;
            return self.status(&p);
        }
        if p["social"].is_string() {
            if c.action != "social/contact/verify" || p["social"] != sha(text(&b["transaction"])?) {
                return Err(INVALID);
            }
        } else if c.action == "social/contact/verify" {
            return Err(INVALID);
        }
        let k = text(&p["kind"])?;
        let v = text(&p["value"])?;
        let key = format!("{k}:{v}");
        let owner = self.owner(k, v)?;
        let mut account = owner.as_deref().map(|id| self.account(id)).transpose()?;
        let registration = c.action == "registration/complete";
        if registration {
            if p["state"] != "completed"
                || num(&p["proofExpiry"])? <= self.now
                || !self.config.matches(text(&b["proof"])?, text(&p["proof"])?)
            {
                return Err(bad("invalid_registration"));
            }
            if !self.config.registration {
                return Err(Fault(FailureKind::Forbidden, "registration_disabled"));
            }
            if account
                .as_ref()
                .is_some_and(|a| a["status"] != "pending_invitation")
            {
                return Err(Fault(FailureKind::Conflict, "identifier_unavailable"));
            }
            self.store.remove("otp", id)?;
        } else {
            if p["state"] == "exhausted" {
                return Err(EXHAUSTED);
            }
            if p["state"] != "pending" || num(&p["expiresAt"])? <= self.now {
                return Err(INVALID_CODE);
            }
            let code = text(&b["code"])?;
            if p["digest"].is_null()
                || !self
                    .config
                    .matches(&format!("otp:{id}:{code}"), text(&p["digest"])?)
            {
                let attempts = num(&p["attempts"])? + 1;
                p["attempts"] = json!(attempts);
                if attempts >= 5 {
                    p["state"] = json!("exhausted")
                }
                self.save("otp", id, &p, num(&p["expiresAt"])? + 600000)?;
                return Err(if attempts >= 5 {
                    EXHAUSTED
                } else {
                    INVALID_CODE
                });
            }
            let mut used = p.clone();
            used["state"] = json!("completed");
            self.save("otp", id, &used, self.now + 300000)?;
            if let Some(key) = p["social"].as_str() {
                return self.verified_contact(key, &p);
            }
            if !p["link"].is_null() {
                let (mut a, _) = self.session(&c.credential, true)?;
                if let Some(owner) = owner {
                    if a["id"] != owner {
                        return Err(Fault(FailureKind::Conflict, "identifier_unavailable"));
                    }
                } else {
                    a["identifiers"].as_array_mut().ok_or(STORAGE)?.push(json!({"id":token(self.config.crypto)?,"kind":k,"value":v,"verifiedAt":self.now,"recoveryEligible":p["recoveryEligible"]}));
                    self.put_account(&a)?;
                }
                self.save("provider", &key, &a["id"], 0)?;
                self.audit(text(&a["id"])?, "identifier_linked")?;
                return Ok(Output::body(json!({"state":"linked","account":a})));
            }
            if k == "email"
                && account
                    .as_ref()
                    .is_none_or(|a| a["status"] == "pending_invitation")
            {
                let proof = token(self.config.crypto)?;
                used["proof"] = json!(self.config.digest(&proof));
                used["proofExpiry"] = json!(self.now + 300000);
                self.save("otp", id, &used, self.now + 300000)?;
                return Ok(Output::body(
                    json!({"state":"registration_required","proof":proof,"challenge":id,"expiresAt":used["proofExpiry"],"eligible":self.config.registration}),
                ));
            }
        }
        if account.is_none() && !self.config.registration {
            return Err(Fault(FailureKind::Forbidden, "registration_disabled"));
        }
        let mut a = match account.take() {
            Some(a) => a,
            None => self.new_account(k, v, "active")?,
        };
        if a["status"] == "disabled" {
            return Err(Fault(FailureKind::Forbidden, "account_disabled"));
        }
        let recovery = identifiers(&a)?
            .iter()
            .any(|i| i["value"] == v && i["kind"] == k && i["recoveryEligible"] == true);
        if self
            .store
            .get("provider", &key)?
            .map_or(!recovery, |id| id != a["id"])
        {
            return Err(Fault(FailureKind::Forbidden, "continuity_proof_required"));
        }
        a["status"] = json!("active");
        self.put_account(&a)?;
        self.save("provider", &key, &a["id"], 0)?;
        self.primary(
            &a,
            json!({"method":k,"recoveryEligible":recovery,"terms":if registration{&c.terms}else{&p["terms"]}}),
            c.requires_totp,
        )
    }
}
