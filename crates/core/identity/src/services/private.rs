use super::*;
pub(super) fn mask(s: &str) -> String {
    if let Some((_, host)) = s.split_once('@') {
        format!("{}***@{host}", s.chars().next().unwrap_or('*'))
    } else {
        format!("***{}", s.get(s.len().saturating_sub(4)..).unwrap_or(""))
    }
}
fn contacts(a: &Value) -> Result<Value> {
    Ok(Value::Array(
        identifiers(a)?
            .iter()
            .map(|v| json!({"kind":v["kind"],"value":v["value"]}))
            .collect(),
    ))
}
impl<S: Store> Service<'_, S> {
    fn usable(&self, q: &Value) -> Result<bool> {
        if q["status"] != "active" || q["expiry"].as_i64().is_some_and(|e| e <= self.now) {
            return Ok(false);
        }
        let a = self.active(text(&q["target"]["accountId"])?)?;
        Ok(identifiers(&a)?
            .iter()
            .any(|v| v["id"] == q["identifierId"]))
    }
    pub(super) fn teacher(&self, code: &str) -> Result<Value> {
        let d = self
            .config
            .digest(&format!("teacher:{}", code.trim().to_ascii_uppercase()));
        let key = self.store.get("quick_digest", &d)?.ok_or(INVALID_CODE)?;
        let row = self.store.get("quick", text(&key)?)?.ok_or(INVALID_CODE)?;
        if !self.usable(&row)? {
            return Err(INVALID_CODE);
        }
        Ok(row["target"].clone())
    }
    fn quick(&self, b: &Value) -> Result<Output> {
        let target = &b["target"];
        let a = self
            .active(text(&target["accountId"])?)
            .map_err(|_| Fault(FailureKind::Conflict, "active_account_required"))?;
        let slot = sha(json!([target["teacherId"], target["schoolId"]]).to_string());
        let mut contacts = Vec::new();
        for i in identifiers(&a)?.iter().filter(|v| v["kind"] == "email") {
            contacts.push(json!({"id":i["id"],"channel":"email","hint":mask(text(&i["value"])?) }));
        }
        let issue = &b["issue"];
        if issue.is_null() {
            let mut current = Value::Null;
            if let Some(k) = self.store.get("quick_active", &slot)?
                && let Some(row) = self.store.get("quick", text(&k)?)?
                && row["target"] == *target
                && self.usable(&row)?
            {
                current = json!({"channel":"email","hint":row["hint"],"expiry":row["expiry"]})
            }
            return Ok(Output::body(
                json!({"active":current,"contacts":contacts,"expiries":b["expiries"]}),
            ));
        }
        let id = text(&issue["requestId"])?;
        if let Some(q) = self.store.get("quick", id)? {
            if q["target"] != *target || q["identifierId"] != issue["identifierId"] {
                return Err(Fault(FailureKind::Conflict, "request_conflict"));
            }
            return Ok(Output::body(json!({"status":q["status"]})));
        }
        let unavailable = Fault(FailureKind::Conflict, "delivery_unavailable");
        let i = identifiers(&a)?
            .iter()
            .find(|v| v["kind"] == "email" && v["id"] == issue["identifierId"])
            .ok_or(unavailable)?;
        let expiry = b["expiries"]
            .get(text(&issue["expiry"])?)
            .ok_or(unavailable)?;
        let code = crypto::authenticator_secret(self.config.crypto)?[..8].to_string();
        let digest = self.config.digest(&format!("teacher:{code}"));
        if self.store.get("quick_digest", &digest)?.is_some() {
            return Err(STORAGE);
        }
        let q = json!({"target":target,"identifierId":i["id"],"hint":mask(text(&i["value"])?),"expiry":expiry,"slot":slot,"status":"pending"});
        self.save("quick", id, &q, 0)?;
        self.save("quick_latest", &slot, &json!(id), 0)?;
        self.save("quick_digest", &digest, &json!(id), 0)?;
        Ok(Output {
            delivery: Some(
                json!({"challenge":id,"purpose":"teacher","kind":"email","destination":i["value"],"code":code}),
            ),
            ..Output::body(json!({"status":"pending"}))
        })
    }
    fn activate(&self, b: &Value) -> Result<Output> {
        let id = text(&b["challenge"])?;
        let mut q = self.store.get("quick", id)?.ok_or(INVALID)?;
        if q["status"] == "pending" {
            let slot = text(&q["slot"])?;
            let status = if b["status"] != "accepted" {
                text(&b["status"])?
            } else if self.store.get("quick_latest", slot)? != Some(json!(id)) {
                "replaced"
            } else {
                if let Some(previous) = self.store.get("quick_active", slot)? {
                    let key = text(&previous)?;
                    if let Some(mut old) = self.store.get("quick", key)? {
                        old["status"] = json!("replaced");
                        self.save("quick", key, &old, 0)?;
                    }
                }
                self.save("quick_active", slot, &json!(id), 0)?;
                "active"
            };
            q["status"] = json!(status);
            self.save("quick", id, &q, 0)?;
        }
        Ok(Output::body(json!({"status":q["status"]})))
    }
    pub(super) fn private(&self, c: &Call) -> Result<Output> {
        let b = &c.body;
        match c.action.as_str() {
            "quick-code" => self.quick(b),
            "quick-delivered" => self.activate(b),
            "delivery" => self.login(c),
            "teacher-lookup" => {
                self.quota(&format!("teacher:{}", c.ip), 20, 600000)?;
                Ok(Output::body(self.teacher(text(&b["code"])?)?))
            }
            "jwks" => Ok(Output::body(self.jwks()?)),
            "check-session" => {
                let sid = text(&b["sid"])?;
                let key = self.store.get("sid", sid)?.ok_or(REAUTH)?;
                let session = self.store.get("session", text(&key)?)?.ok_or(REAUTH)?;
                let a = self.active(text(&b["sub"])?)?;
                if session["issuer"] != self.config.origin
                    || session["accountId"] != a["id"]
                    || session["id"] != sid
                    || session["version"] != a["securityVersion"]
                    || num(&session["expiresAt"])? <= self.now
                {
                    return Err(REAUTH);
                }
                let admin = identifiers(&a)?.iter().find(|v| {
                    v["kind"] == "email"
                        && self.config.admin_emails.iter().any(|e| v["value"] == *e)
                });
                Ok(Output::body(
                    json!({"email":admin.map(|v|&v["value"]),"scope":session["teacherScope"]}),
                ))
            }
            "resolve-policy" => {
                let id = if let Some(key) = b["challenge"].as_str() {
                    if let Some(otp) = self.store.get("otp", key)? {
                        self.owner(text(&otp["kind"])?, text(&otp["value"])?)?
                    } else {
                        None
                    }
                } else {
                    None
                };
                Ok(Output::body(json!(id)))
            }
            "context" => {
                let (a, s) = self.session(&c.credential, false)?;
                Ok(Output::body(
                    json!({"subject":a["id"],"scope":s["teacherScope"],"strong":s["secondAt"].is_number()}),
                ))
            }
            "inspect" => {
                let email = normalize("email", text(&b["email"])?)?;
                let Some(id) = self.owner("email", &email)? else {
                    return Ok(Output::body(Value::Null));
                };
                let a = self.account(&id)?;
                Ok(Output::body(
                    json!({"subjectId":id,"email":email,"status":a["status"],"identifiers":contacts(&a)?,
                "totpEnabled":self.security(&id)?["secret"].is_string(),"activeSessions":self.store.sessions(&id,self.now)?}),
                ))
            }
            "primary" | "contacts" => {
                let a = self.account(text(&b["subjectId"])?)?;
                if c.action == "contacts" {
                    return Ok(Output::body(contacts(&a)?));
                }
                Ok(Output::body(
                    json!({"email":typed(&a,"email"),"phone":typed(&a,"phone"),"methods":[]}),
                ))
            }
            "revoke" => {
                let q = &b["command"];
                let id = text(&q["subjectId"])?;
                let key = sha(json!([b["operator"], q["requestId"]]).to_string());
                let e = if let Some(row) = self.store.get("revoke", &key)? {
                    if row["input"] != *b {
                        return Err(Fault(FailureKind::Conflict, "account_command_conflict"));
                    }
                    row["event"].clone()
                } else {
                    let mut a = self.account(id)?;
                    self.invalidate(&mut a, "administrator_revoked")?;
                    let e = json!({"id":token(self.config.crypto)?,"actorId":b["operator"],"resourceId":id,"reason":q["reason"],"createdAt":iso(self.now)?});
                    self.save("revoke", &key, &json!({"input":b,"event":e}), 0)?;
                    self.save("outbox", text(&e["id"])?, &e, 0)?;
                    e
                };
                Ok(Output {
                    body: json!({"eventId":e["id"],"auditProjectionPending":true}),
                    projection: Some(e),
                    ..Default::default()
                })
            }
            "ack" => {
                let k = if b["id"].is_string() {
                    text(&b["id"])?.to_owned()
                } else {
                    format!("language:{}", text(&b["accountId"])?)
                };
                if self.store.get("outbox", &k)?.as_ref() == Some(b) {
                    self.store.remove("outbox", &k)?
                }
                Ok(Output::success())
            }
            "claim-limit" => {
                self.quota(&format!("claim:{}", c.ip), 20, 600000)?;
                Ok(Output::success())
            }
            "claim-review" | "claim-prepare" | "claim-finish" | "claim-id" => self.claim(c),
            _ => Err(Fault(FailureKind::Missing, "not_found")),
        }
    }
}
