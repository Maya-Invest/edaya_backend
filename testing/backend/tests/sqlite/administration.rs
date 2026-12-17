use super::*;

#[edaya_foundation::scenario]
fn school_platform_routes_check_school_scope_before_suspension() -> Result<()> {
    let db = school();
    let platform_db = platform_db();
    let platform = edaya_sqlite::platform::PlatformStore::new(FixtureSql(&platform_db));
    let school = SchoolId::new("eden")?;
    let store = Store::open(FixtureSql(&db), &school)?;
    let post = |policy_school: &str, path: &str, body: Value| {
        let mut policy =
            edaya_platform::services::capabilities(&platform, &SchoolId::new(policy_school)?)?;
        policy.active = false;
        let request = SchoolRequest {
            policy: Some(Box::new(policy)),
            school: school.clone(),
            principal: Principal {
                subject: SubjectId::new("owner")?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            kind: Some(Kind::Staff),
            actor: Some(ActorId::new("staff-id")?),
            year: None,
            method: "POST".into(),
            path: path.into(),
            body,
        };
        dispatch(&store, request, "2026-10-31T08:30:00Z".parse().unwrap())
    };

    let capabilities = "/core/school-administration/capabilities";
    let manager = "internal-school-manager";
    for path in [capabilities, manager] {
        assert_eq!(post("other", path, json!({})), Err(Error::Forbidden));
    }
    assert_eq!(post("eden", capabilities, json!({}))?["active"], false);
    assert_eq!(
        post("eden", capabilities, json!({"extra": true})),
        Err(Error::Invalid("Invalid capabilities request"))
    );
    let verified = post("eden", manager, Value::Null)?;
    assert_eq!(verified["schoolId"], "eden");
    assert_eq!(verified["subject"], "owner");
    assert_eq!(
        post("eden", "/core/queries/get-school-overview", json!({})),
        Err(Error::Suspended)
    );
    Ok(())
}

fn manager(db: &Database, group: &str, action: &str, input: Value) -> Result<Value> {
    let path = match group {
        "ownership" => "internal-ownership",
        "support" => "internal-school-support",
        "preferences" => "internal-school-preferences",
        _ => unreachable!(),
    };
    let request = edaya_http::platform::PlatformRequest {
        path: path.into(),
        method: "POST".into(),
        principal: Principal {
            subject: SubjectId::new("owner")?,
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        body: json!([{"configure":true,"schoolId":"eden","staffId":"staff-id","subject":"owner"},action,input]),
    };
    let store = edaya_sqlite::platform::PlatformStore::new(FixtureSql(db));
    let now = "2026-10-31T08:30:00.000Z".parse().unwrap();
    if group == "ownership" {
        edaya_http::invitation::dispatch(
            &store,
            request,
            Some("test-fixture-invitation-material-only"),
            now,
        )
    } else {
        edaya_http::platform::dispatch(&store, request, now)
    }
}

#[edaya_foundation::scenario]
fn owner_can_revoke_a_transfer_and_replay_preferences() -> Result<()> {
    let db = platform_db();
    let call = |group, action, input| manager(&db, group, action, input);
    let issued = call(
        "ownership",
        "start",
        json!({"requestId":"owner-transfer","email":"next@example.test","locale":"en","retainOutgoingStaff":true}),
    )?;
    assert_eq!(issued["status"], "pending");
    assert_eq!(
        call("ownership", "list", json!({}))?["items"][0]["id"],
        issued["id"]
    );
    let cancel = json!({"requestId":"revoke","id":issued["id"],"revision":issued["revision"],"action":"revoke"});
    assert_eq!(call("ownership", "act", cancel)?["status"], "revoked");
    let before = call("preferences", "get", json!({}))?;
    let change = json!({"requestId":"change","revision":before["revision"],"preferences":{"automaticInvitations":false,"notifications":{"enabled":["sms","email"],"preferred":"sms"},"teacherCodes":false}});
    let after = call("preferences", "update", change.clone())?;
    assert_eq!(after["preferences"]["teacherCodes"], false);
    assert_eq!(after, call("preferences", "update", change)?);
    assert_eq!(after, call("preferences", "get", json!({}))?);
    Ok(())
}

#[edaya_foundation::scenario]
fn manager_support_is_scoped_and_grants_require_a_decision() -> Result<()> {
    let db = platform_db();
    let call = |action, input| manager(&db, "support", action, input);
    assert_eq!(call("context", json!({}))?["schoolId"], "eden");
    let create =
        json!({"requestId":"case","subject":" Directory ","description":"Verify new term"});
    let mut other = create.clone();
    other["schoolId"] = json!("other");
    assert!(call("create", other).is_err());
    let case = call("create", create.clone())?;
    assert_eq!(case, call("create", create)?);
    assert_eq!(call("list", json!({}))?["items"][0]["id"], case["id"]);
    let reply = json!({"id":case["id"],"revision":case["revision"],"requestId":"confirm","text":"Confirmed"});
    let mut internal = reply.clone();
    internal["internal"] = json!(true);
    assert!(call("reply", internal).is_err());
    assert_eq!(call("reply", reply)?["revision"], 2);
    let grant = platform_call(
        &db,
        "auditor",
        "support/request-access",
        json!({"requestId":"access","caseId":case["id"],"minutes":5,"actions":["school.summary"]}),
    )?;
    assert_eq!(
        call("grants", json!({}))?["items"][0]["status"],
        "requested"
    );
    let decision = json!({"requestId":"approve","id":grant["id"],"revision":grant["revision"],"decision":"approve"});
    assert_eq!(call("decide-access", decision)?["status"], "approved");
    Ok(())
}
#[edaya_foundation::scenario]
fn published_onboarding_versions_and_country_filter() -> Result<()> {
    use edaya_http::onboarding::catalog;
    let datasets = "/core/onboarding/datasets";
    assert_eq!(
        catalog(datasets, json!({"country":"FR"}))?["datasets"],
        json!([])
    );
    assert!(
        !catalog(datasets, json!({}))?["datasets"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        catalog(
            "/core/onboarding/structure-templates",
            json!({"country":"CI"})
        )?["countryCode"],
        "CI"
    );
    assert_eq!(
        catalog(
            "/core/onboarding/datasets/ci-general-secondary/1.0.0",
            json!({})
        )?["id"],
        "ci-general-secondary"
    );
    assert!(
        catalog(
            "/core/onboarding/datasets/ci-general-secondary/2.0.0",
            json!({})
        )
        .is_err()
    );
    Ok(())
}
