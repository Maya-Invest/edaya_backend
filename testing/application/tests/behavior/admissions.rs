use super::*;
fn invitation(s: &mut School) -> Value {
    s.ok(
        InviteSchool,
        json!({"requestId":"offer","email":"head@example.test","locale":"en"}),
    )
}
fn accept(row: &Value, who: &str) -> Value {
    json!({"id":row["id"],"requestId":format!("accept-{who}"),"subjectId":who,"version":row["version"]})
}
fn change(row: &Value, action: &str) -> Value {
    json!({"id":row["id"],"requestId":action,"revision":row["revision"],"action":action})
}
#[test]
fn revoked_after_review_cannot_be_redeemed() {
    scenario(|s| {
        let row = invitation(s);
        let review = s.ok(Review, row["id"].clone());
        assert_eq!(review["maskedContact"], "h•••@example.test");
        let revoked = s.ok(ChangeInvite, change(&row, "revoke"));
        s.restart();
        s.conflict(Admit, accept(&review, "head"), "INVITATION_UNAVAILABLE");
        s.conflict(Review, row["id"].clone(), "INVITATION_UNAVAILABLE");
        assert!(s.ok(MailClaim, Value::Null).is_null());
        revoked["status"].clone()
    })
}
#[test]
fn competing_claims_preserve_the_first_accepted_subject() {
    scenario(|s| {
        let id = invitation(s)["id"].clone();
        let first = s.ok(Review, id.clone());
        let second = s.ok(Review, id.clone());
        s.ok(Admit, accept(&first, "head"));
        s.conflict(Admit, accept(&second, "other"), "INVITATION_UNAVAILABLE");
        s.restart();
        s.ok(Admit, accept(&first, "head"));
        let result = s.ok(Review, id);
        assert_eq!(result["acceptedSubjectId"], "head");
        result["acceptedSubjectId"].clone()
    })
}
#[test]
fn invitation_resend_rejects_stale_claim_and_delivery_receipt() {
    scenario(|s| {
        let row = invitation(s);
        let review = s.ok(Review, row["id"].clone());
        let old = s.ok(MailClaim, Value::Null);
        assert_eq!(old["id"], row["id"]);
        assert!(s.ok(MailClaim, Value::Null).is_null());
        let updated = s.ok(ChangeInvite, change(&row, "resend"));
        assert_eq!(updated["deliveryVersion"], 2);
        s.conflict(Admit, accept(&review, "head"), "INVITATION_UNAVAILABLE");
        let claim = s.ok(MailClaim, Value::Null);
        let receipt = |v: &Value| json!({"id":v["id"],"version":v["version"],"key":v["message"]["idempotencyKey"],"result":"sent"});
        assert!(claim["message"]["idempotencyKey"].is_string());
        s.ok(MailComplete, receipt(&old));
        assert_eq!(
            s.ok(Invites, json!({}))["items"][0]["delivery"],
            "uncertain"
        );
        s.ok(MailComplete, receipt(&claim));
        s.ok(MailComplete, receipt(&claim));
        let current = s.ok(Invites, json!({}))["items"][0].clone();
        assert_eq!(current["delivery"], "sent");
        assert_eq!(current["revision"], updated["revision"]);
        json!([current["delivery"], current["deliveryVersion"]])
    })
}

fn completed_mail_after_restart(s: &mut School, outcome: &str) -> Value {
    let issued = invitation(s);
    let claim = s.ok(MailClaim, Value::Null);
    let receipt = json!({"id":claim["id"],"version":claim["version"],"key":claim["message"]["idempotencyKey"],"result":outcome});
    s.ok(MailComplete, receipt.clone());
    s.restart();
    s.ok(MailComplete, receipt);
    assert!(s.ok(MailClaim, Value::Null).is_null());
    let latest = s.ok(Invites, json!({}))["items"][0].clone();
    assert_eq!(latest["delivery"], outcome);
    assert_eq!(latest["revision"], issued["revision"]);
    assert_eq!(latest["deliveryVersion"], claim["version"]);
    json!([latest["delivery"], latest["deliveryVersion"]])
}
#[test]
fn ambiguous_invitation_delivery_is_held_for_review_after_restart() {
    scenario(|s| completed_mail_after_restart(s, "uncertain"))
}
#[test]
fn confirmed_mail_receipt_survives_restart_and_replay() {
    scenario(|s| completed_mail_after_restart(s, "sent"))
}

#[test]
fn installing_a_curriculum_without_periods_initializes_the_published_year_once() {
    with_fixture(
        |seed| {
            for key in [
                "grades",
                "classes",
                "subjects",
                "classSubjects",
                "periods",
                "assignments",
                "lessons",
                "definitions",
            ] {
                seed[key] = json!([]);
            }
            seed["years"][1]["status"] = json!("archived");
        },
        |s| {
            let fixture: Value =
                serde_json::from_str(include_str!("../../fixtures/provision.json")).unwrap();
            let mut command = fixture["structure"].clone();
            command["academicYearId"] = json!("y2");
            s.conflict(InstallStructure, command.clone(), "ACADEMIC_YEAR_ARCHIVED");
            command.as_object_mut().unwrap().remove("academicYearId");
            s.fails(
                Teacher,
                InstallStructure,
                command.clone(),
                Failure::Forbidden,
            );
            let installed = s.ok(InstallStructure, command.clone());
            assert_eq!(installed["gradeLevelCount"], 1);
            assert_eq!(installed["classGroupCount"], 2);
            let subjects = installed["subjectCount"].as_u64().unwrap();
            assert!(subjects > 0);
            assert_eq!(installed["classSubjectCount"], 2 * subjects);
            s.restart();
            s.conflict(InstallStructure, command, "STRUCTURE_ALREADY_CONFIGURED");
            installed
        },
    )
}
