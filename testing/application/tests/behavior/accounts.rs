//! Commands run through the account service on SQLite and its private Worker binding.
use super::*;
use edaya_identity::services::{Call, Output};

const EMAIL: &str = "principal@example.test";

impl School {
    fn account_call(&mut self, action: &str, body: Value, credential: &str) -> AccountAnswer {
        self.0.account(&Call {
            action: action.into(),
            body,
            credential: credential.into(),
            ip: "127.0.0.1".into(),
            ..Default::default()
        })
    }
    fn account_ok(&mut self, action: &str, body: Value, credential: &str) -> Output {
        self.account_call(action, body, credential)
            .unwrap_or_else(|e| panic!("{action}: {e}"))
    }
    fn denied(&mut self, action: &str, body: Value, credential: &str, code: &str) {
        let failure = self
            .account_call(action, body, credential)
            .err()
            .expect("account command was accepted");
        // The receiving adapter must preserve the denial across a private call.
        assert_eq!(
            edaya_identity::domain::error_code(&failure),
            Some(code),
            "{action} returned {failure}"
        );
    }
    fn challenge(&mut self) -> Value {
        self.account_ok("otp/start", json!({"kind":"email","value":EMAIL}), "")
            .delivery
            .unwrap()
    }
    fn register(&mut self) -> Output {
        let attempt = self.challenge();
        let verified = self.account_ok("otp/verify", attempt.clone(), "");
        assert_eq!(verified.body["state"], "registration_required");
        self.account_ok(
            "registration/complete",
            json!({"challenge":attempt["challenge"],"proof":verified.body["proof"]}),
            "",
        )
    }
}

#[test]
fn verification_limit_survives_restart_and_exhausts_the_original_challenge() {
    scenario(|s| {
        let proof = s.challenge();
        for i in 1..=5 {
            if i == 4 {
                s.restart();
            }
            s.denied(
                "otp/verify",
                json!({"challenge":proof["challenge"],"code":"invalid"}),
                "",
                if i == 5 {
                    "attempts_exhausted"
                } else {
                    "invalid_code"
                },
            );
        }
        s.denied("otp/verify", proof.clone(), "", "attempts_exhausted");
        let status = s.account_ok("otp/status", proof, "");
        assert_eq!(status.body["lifecycle"], "exhausted");
        status.body["lifecycle"].clone()
    })
}
#[test]
fn replaced_consumed_and_expired_challenges_cannot_create_an_account() {
    scenario(|s| {
        let previous = s.challenge();
        s.0.advance_identity(61_000);
        let next = s.challenge();
        s.denied("otp/verify", previous, "", "invalid_code");
        let result = s.account_ok("otp/verify", next.clone(), "");
        s.denied("otp/verify", next, "", "invalid_code");
        assert_eq!(result.body["state"], "registration_required");
        s.0.advance_identity(61_000);
        let expired = s.challenge();
        s.0.advance_identity(301_000);
        s.denied("otp/verify", expired, "", "invalid_code");
        let account = s.account_ok("inspect", json!({"email":EMAIL}), "");
        assert!(account.body.is_null());
        result.body["state"].clone()
    })
}
#[test]
fn account_revocation_invalidates_every_session_and_replays_one_audit_event() {
    scenario(|s| {
        let first = s.register();
        let user = &first.body["user"]["id"];
        s.0.advance_identity(61_000);
        let proof = s.challenge();
        let second = s.account_ok("otp/verify", proof, "");
        assert_ne!(first.body["session"]["id"], second.body["session"]["id"]);
        let mut request = json!({"operator":"audit","command":{"subjectId":user,"requestId":"revocation","reason":"Device lost"}});
        let event = s.account_ok("revoke", request.clone(), "");
        assert!(event.body["eventId"].is_string());
        s.restart();
        assert_eq!(s.account_ok("revoke", request.clone(), "").body, event.body);
        request["command"]["reason"] = json!("changed");
        s.denied("revoke", request, "", "account_command_conflict");
        for session in [first, second] {
            s.denied(
                "session",
                json!({}),
                session.credential.as_ref().unwrap(),
                "reauthentication_required",
            );
        }
        event.body["auditProjectionPending"].clone()
    })
}

#[test]
fn privileged_sign_in_requires_enrollment_and_recovery_is_single_use() {
    scenario(|s| {
        let first = s.register();
        let old = first.credential.unwrap();
        s.0.advance_identity(61_000);
        let proof = s.challenge();
        let pending =
            s.0.account(&Call {
                action: "otp/verify".into(),
                body: proof,
                requires_totp: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(pending.body["state"], "enrollment_required");
        assert!(pending.credential.is_none());
        let enroll = s.account_ok("totp/enroll", pending.body, "");
        let code = super::account::authenticator(
            &enroll.body,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64
                + 61_000,
        );
        let verified = s.account_ok(
            "totp/confirm",
            json!({"code":code,"challenge":enroll.body["challenge"]}),
            "",
        );
        let recovery = &verified.body["recoveryCodes"][0];
        assert!(recovery.is_string());
        s.denied("session", json!({}), &old, "reauthentication_required");
        let device = verified.credential.unwrap();
        let protection = s.account_ok("security", json!({}), &device);
        assert_eq!(protection.body["totpEnabled"], true);
        s.0.advance_identity(61_000);
        let login = s.challenge();
        let pending = s.account_ok("otp/verify", login, "");
        assert_eq!(pending.body["state"], "totp_required");
        let reset = s.account_ok(
            "recovery",
            json!({"challenge":pending.body["challenge"],"code":recovery}),
            "",
        );
        assert_eq!(reset.body["state"], "enrollment_required");
        assert!(reset.credential.is_none());
        s.restart();
        s.denied("session", json!({}), &device, "reauthentication_required");
        s.0.advance_identity(61_000);
        let login = s.challenge();
        let pending = s.account_ok("otp/verify", login, "");
        s.denied(
            "recovery",
            json!({"challenge":pending.body["challenge"],"code":recovery}),
            "",
            "invalid_code",
        );
        reset.body["state"].clone()
    })
}

#[test]
fn a_late_delivery_cannot_reactivate_a_replaced_teacher_code() {
    scenario(|s| {
        let user = s.register().body;
        let target = json!({"teacherId":"t","schoolId":"eden","accountId":user["user"]["id"]});
        let profile = s.account_ok("quick-code", json!({"target":target}), "");
        let id = &profile.body["contacts"][0]["id"];
        let issue = |key: &str| json!({"target":target,"expiries":{"open":null},"issue":{"requestId":key,"identifierId":id,"expiry":"open"}});
        let one = s.account_ok("quick-code", issue("a"), "").delivery.unwrap();
        let two = s.account_ok("quick-code", issue("b"), "").delivery.unwrap();
        let finish = |key: &str| json!({"challenge":key,"status":"accepted"});
        let active = s.account_ok("quick-delivered", finish("b"), "");
        assert_eq!(active.body["status"], "active");
        assert_eq!(
            s.account_ok("quick-delivered", finish("a"), "").body["status"],
            "replaced"
        );
        s.denied("teacher-lookup", one, "", "invalid_code");
        assert_eq!(s.account_ok("teacher-lookup", two, "").body, target);
        assert!(
            s.account_ok("quick-code", issue("b"), "")
                .delivery
                .is_none()
        );
        active.body
    })
}
#[test]
fn changing_the_verified_contact_invalidates_an_outstanding_claim() {
    scenario(|s| {
        let mut review = json!({"id":"one","kind":"school-creation","schoolName":"Eden","channel":"email","value":EMAIL,"maskedContact":"p***","expiresAt":4102444800000_i64});
        let ticket = s.account_ok("claim-review", json!({"review":review}), "");
        assert_eq!(ticket.body["action"], "register");
        review["value"] = json!("other@example.test");
        s.denied(
            "claim-prepare",
            json!({"claim":ticket.body["claim"],"review":review,"requestId":"test"}),
            "",
            "invalid_invitation",
        );
        let wrong = s.register().credential.unwrap();
        let switch = s.account_ok("claim-review", json!({"review":review}), &wrong);
        assert_eq!(switch.body["action"], "switch_account");
        s.denied(
            "claim-prepare",
            json!({"claim":switch.body["claim"],"review":review}),
            &wrong,
            "invitation_account_mismatch",
        );
        switch.body["action"].clone()
    })
}

#[test]
fn removing_an_identifier_keeps_a_recovery_contact_and_invalidates_the_old_session() {
    scenario(|s| {
        let account = s.register();
        let session = account.credential.unwrap();
        let id = &account.body["account"]["identifiers"][0]["id"];
        s.denied(
            "identifiers/unlink",
            json!({"identifierId":id}),
            &session,
            "recovery_identifier_required",
        );
        let attempt = s.account_ok(
            "identifiers/start",
            json!({"kind":"email","value":"backup@example.test","recoveryEligible":true}),
            &session,
        );
        let linked = s.account_ok("otp/verify", attempt.delivery.unwrap(), &session);
        assert_eq!(linked.body["state"], "linked");
        let backup = &linked.body["account"]["identifiers"][1]["id"];
        s.account_ok(
            "identifiers/messaging-primary",
            json!({"identifierId":backup}),
            &session,
        );
        let subject = json!({"subjectId":account.body["user"]["id"]});
        let all = s.account_ok("contacts", subject.clone(), "");
        assert_eq!(all.body.as_array().unwrap().len(), 2);
        let primary = s.account_ok("primary", subject.clone(), "");
        assert_eq!(primary.body["email"], "backup@example.test");
        s.account_ok("identifiers/unlink", json!({"identifierId":id}), &session);
        s.restart();
        s.denied("session", json!({}), &session, "reauthentication_required");
        let current = s.account_ok("contacts", subject, "");
        assert_eq!(
            current.body,
            json!([{"kind":"email","value":"backup@example.test"}])
        );
        current.body
    })
}
#[test]
fn sign_out_revokes_only_the_selected_session_before_global_logout() {
    scenario(|s| {
        let one = s.register();
        let first = one.credential.as_ref().unwrap();
        s.0.advance_identity(61_000);
        let challenge = s.challenge();
        let two = s.account_ok("otp/verify", challenge, "");
        s.account_ok("session", json!({}), first);
        let second = two.credential.as_ref().unwrap();
        s.account_ok("sign-out", json!({}), one.credential.as_ref().unwrap());
        s.denied("session", json!({}), first, "reauthentication_required");
        let live = s.account_ok("session", json!({}), second);
        assert_eq!(live.body["user"]["id"], two.body["user"]["id"]);
        s.denied(
            "access-token",
            json!({"resource":"https://other.example.test"}),
            second,
            "invalid_resource",
        );
        s.account_ok("sign-out-all", json!({}), second);
        s.denied("session", json!({}), second, "reauthentication_required");
        let status = s.account_ok("inspect", json!({"email":EMAIL}), "");
        assert_eq!(status.body["activeSessions"], 0);
        status.body["activeSessions"].clone()
    })
}
#[test]
fn disabling_personal_mfa_requires_a_strong_session_and_revokes_it() {
    scenario(|s| {
        let login = s.register().credential.unwrap();
        let enroll = s.account_ok("totp/enroll", json!({}), &login);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let code = super::account::authenticator(&enroll.body, now);
        let input = json!({"challenge":enroll.body["challenge"],"code":code});
        let strong = s
            .account_ok("totp/confirm", input.clone(), "")
            .credential
            .unwrap();
        s.denied("totp/confirm", input, "", "reauthentication_required");
        s.denied("totp/enroll", json!({}), &strong, "totp_already_enabled");
        let refused = s.0.account(&Call {
            action: "totp/disable".into(),
            body: json!({}),
            credential: strong.clone(),
            requires_totp: true,
            ..Default::default()
        });
        assert_eq!(refused.err().as_deref(), Some("totp_required"));
        let answer = s.account_ok("totp/disable", json!({}), &strong);
        assert_eq!(answer.body["success"], true);
        s.denied("session", json!({}), &strong, "reauthentication_required");
        s.0.advance_identity(61_000);
        let challenge = s.challenge();
        let next = s.account_ok("otp/verify", challenge, "");
        assert!(next.credential.is_some());
        next.body["state"].clone()
    })
}
