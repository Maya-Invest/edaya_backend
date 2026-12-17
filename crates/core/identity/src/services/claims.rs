use super::*;
const BAD: Fault = bad("invalid_invitation");
impl<S: Store> Service<'_, S> {
    pub(super) fn claim(&self, c: &Call) -> Result<Output> {
        let b = &c.body;
        let review = c.action == "claim-review";
        let ticket = if review {
            Value::Null
        } else {
            let raw = self
                .config
                .open("claim", text(&b["claim"])?)
                .map_err(|_| BAD)?;
            let claim: Value = serde_json::from_str(&raw).map_err(|_| BAD)?;
            if num(&claim["expiresAt"])? <= self.now {
                return Err(BAD);
            }
            claim
        };
        if c.action == "claim-id" {
            return Ok(Output::body(ticket["id"].clone()));
        }
        let row = &b["review"];
        if !row.is_object() || num(&row["expiresAt"])? <= self.now {
            return Err(BAD);
        }
        let (k, v) = (text(&row["channel"])?, text(&row["value"])?);
        if normalize(k, v)? != v {
            return Err(BAD);
        }
        let owner = self.owner(k, v)?;
        let account = owner.as_deref().map(|id| self.account(id)).transpose()?;
        let exists = account
            .as_ref()
            .is_some_and(|a| a["status"] != "pending_invitation");
        let session = if c.credential.is_empty() {
            None
        } else {
            let (a, s) = self.session(&c.credential, false)?;
            if s["teacherScope"].is_object() {
                return Err(Fault(FailureKind::Forbidden, "standard_sign_in_required"));
            }
            Some((a, s))
        };
        if review {
            let expiry = num(&row["expiresAt"])?.min(self.now + 900000);
            let claim=self.config.seal("claim",&json!({"id":row["id"],"contact":sha(json!([k,v]).to_string()),"redemption":token(self.config.crypto)?,"register":!exists,"expiresAt":expiry}).to_string())?;
            let mut result = json!({"expiresAt":expiry,"claim":claim,"schoolName":row["schoolName"],"maskedContact":row["maskedContact"],"kind":row["kind"]});
            let action = if let Some((a, _)) = session {
                if Some(text(&a["id"])?) == owner.as_deref() {
                    "accept"
                } else {
                    if let Some(i) = identifiers(&a)?.first() {
                        result["currentAccountMaskedContact"] =
                            json!(private::mask(text(&i["value"])?))
                    }
                    "switch_account"
                }
            } else if exists {
                "sign_in"
            } else {
                "register"
            };
            result["action"] = json!(action);
            return Ok(Output::body(result));
        }
        if ticket["id"] != row["id"] || ticket["contact"] != sha(json!([k, v]).to_string()) {
            return Err(BAD);
        }
        let mut body = json!({"kind":row["kind"],"state":"accepted"});
        if !row["schoolId"].is_null() {
            body["schoolId"] = row["schoolId"].clone()
        }
        if row["kind"] == "school-creation" {
            body["creationInvitationId"] = row["id"].clone()
        }
        let required = self.config.privileged_totp && row["privileged"] == true;
        let prepare = c.action == "claim-prepare";
        if let Some((a, s)) = session {
            if owner.as_deref() != Some(text(&a["id"])?) {
                return Err(Fault(FailureKind::Forbidden, "invitation_account_mismatch"));
            }
            if required && !s["secondAt"].is_number() {
                return Err(Fault(FailureKind::Forbidden, "authenticator_required"));
            }
            return Ok(Output::body(if prepare {
                json!({"subjectId":a["id"]})
            } else {
                body
            }));
        }
        if ticket["register"] != true || exists {
            return Err(REAUTH);
        }
        let key = text(&ticket["redemption"])?;
        let expiry = num(&ticket["expiresAt"])?;
        let mut pending = self.store.get("claim", key)?.unwrap_or_default();
        if !pending.is_null() && pending["requestId"] != b["requestId"] {
            return Err(BAD);
        }
        let mut a = if let Some(a) = account {
            a
        } else if prepare {
            self.new_account(k, v, "pending_invitation")?
        } else {
            return Err(BAD);
        };
        if let Some(id) = row["acceptedSubjectId"].as_str()
            && a["id"] != id
        {
            return Err(BAD);
        }
        if prepare {
            if pending.is_null() {
                pending = json!({"requestId":b["requestId"],"accountId":a["id"],"terms":c.terms,"attempts":0});
                self.put_account(&a)?;
            }
            if pending["accountId"] != a["id"] {
                return Err(BAD);
            }
            if (required || self.admin(&a)?) && pending["step"].is_null() {
                if pending["secret"].is_null() {
                    pending["secret"] = json!(
                        self.config
                            .seal("totp", &crypto::authenticator_secret(self.config.crypto)?)?
                    )
                }
                let secret = self.config.open("totp", text(&pending["secret"])?)?;
                let attempts = num(&pending["attempts"])?;
                if attempts >= 5 {
                    return Err(EXHAUSTED);
                }
                if b["authenticatorCode"].is_null() {
                    self.save("claim", key, &pending, expiry)?;
                    body["state"] = json!("enrollment_required");
                    body["secret"] = json!(secret);
                    return Ok(Output::body(body));
                }
                pending["attempts"] = json!(attempts + 1);
                self.save("claim", key, &pending, expiry)?;
                pending["step"] = json!(crypto::verify_totp(
                    &secret,
                    text(&b["authenticatorCode"])?,
                    self.now,
                    -1
                )?);
            }
            self.save("claim", key, &pending, expiry)?;
            return Ok(Output::body(json!({"subjectId":a["id"]})));
        }
        if pending["accountId"] != a["id"] || a["id"] != b["accepted"] {
            return Err(BAD);
        }
        let strong = pending["step"].is_number();
        if !strong && (required || self.admin(&a)?) {
            return Err(REAUTH);
        }
        if strong {
            let (codes, hashes) = second_factor::codes(self.config.crypto)?;
            self.save("security",text(&a["id"])?,&json!({"secret":pending["secret"],"lastStep":pending["step"],"recoveryHashes":hashes}),0)?;
            body["recoveryCodes"] = json!(codes);
        }
        self.store.remove("claim", key)?;
        a["status"] = json!("active");
        self.put_account(&a)?;
        let mut output = self.complete(
            &a,
            &json!({"primaryAt":self.now,"method":k,"terms":pending["terms"]}),
            strong,
        )?;
        output.body = body;
        Ok(output)
    }
}
