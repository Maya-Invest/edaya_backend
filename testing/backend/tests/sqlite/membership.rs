use super::*;
mod inbox;

#[edaya_foundation::scenario]
fn ownership_is_recoverable_after_school_commit_and_rechecks_membership() {
    use edaya_platform::domain::{
        onboarding::{
            claims::{Acceptance, Decision},
            invitation::{Command, Issue},
        },
        support::Manager,
    };
    use edaya_platform::{
        ports::onboarding::Claims,
        services::onboarding::{claims, invitation::Invitations},
    };
    use edaya_sqlite::platform::PlatformStore;
    let now: Instant = "2026-10-31T08:30:00.000Z".parse().unwrap();
    let subject = SubjectId::new("owner").unwrap();
    let school_id = SchoolId::new("eden").unwrap();
    let principal = Principal {
        subject: subject.clone(),
        teacher_scope: None,
        assurance: Assurance::Verified,
    };
    let manager = || {
        Some(Manager {
            subject: subject.clone(),
            staff_id: ActorId::new("staff-id").unwrap(),
            school_id: school_id.clone(),
            configure: true,
        })
    };
    let platform = platform_db();
    let db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let repo = PlatformStore::new(FixtureSql(&platform));
    let local = Store::open(FixtureSql(&db), &school_id).unwrap();
    let vault = edaya_http::invitation::Security(Some("fixture-key"));
    let issue = Invitations::open(&repo, &principal, manager(), true, now)
        .unwrap()
        .execute(
            Command::Issue(Issue {
                request_id: "transfer".into(),
                email: "owner2@example.test".into(),
                locale: Default::default(),
                retain_outgoing_staff: true,
            }),
            &vault,
        )
        .unwrap();
    let mut command = Acceptance {
        id: issue.id.clone(),
        subject_id: SubjectId::new("owner2").unwrap(),
        request_id: "attempt".into(),
        version: 1,
    };
    db.execute_batch("INSERT INTO staff_members(doc) SELECT json_set(doc,'$.id','other-id','$.subjectId','owner2','$.isActive',json('false')) FROM staff_members WHERE id='staff-id'").unwrap();
    let plan = claims::accept(&repo, command.clone(), now)
        .unwrap()
        .unwrap();
    let rejected = edaya_school::services::onboarding::claims::apply(&local, &plan).unwrap();
    assert!(rejected == Decision::Inactive);
    assert!(
        claims::finalize(&repo, &plan, rejected, now)
            .unwrap()
            .check()
            .is_err()
    );
    assert!(repo.outstanding(None).unwrap().is_none());
    db.execute_batch(
        "UPDATE staff_members SET doc=json_set(doc,'$.isActive',json('true')) WHERE id='other-id'",
    )
    .unwrap();
    command.request_id = "accept".into();
    let plan = claims::accept(&repo, command.clone(), now)
        .unwrap()
        .unwrap();
    assert!(Invitations::open(&repo, &principal, manager(), true, now).is_err());
    assert!(
        edaya_school::services::onboarding::claims::apply(&local, &plan).unwrap()
            == Decision::Accepted
    );
    // The response was lost. Resume from persisted state on both sides.
    let recovered = repo.outstanding(None).unwrap().unwrap();
    let result = edaya_school::services::onboarding::claims::apply(&local, &recovered).unwrap();
    assert!(result == Decision::Accepted);
    claims::finalize(&repo, &recovered, result, now)
        .unwrap()
        .check()
        .unwrap();
    assert!(claims::accept(&repo, command, now).unwrap().is_none());
    assert!(repo.outstanding(None).unwrap().is_none());
    assert!(Invitations::open(&repo, &principal, manager(), false, now).is_err());
    let outgoing = edaya_school::services::current_session(
        &local,
        &school_id,
        &principal,
        Default::default(),
        now,
    )
    .unwrap();
    assert!(
        outgoing
            .actor
            .profile()
            .grants
            .iter()
            .all(|g| g.source != "owner")
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM staff_members", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(platform.query_row("SELECT count(*) FROM platform_audit WHERE action='school.ownership-transfer.accept'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
}

#[edaya_foundation::scenario]
fn grant_discovery_requires_a_single_profile_and_onboarding_requires_staff() -> Result<()> {
    use edaya_school::services::{identities, implicit_identity};
    let db = school();
    let school = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    let discover = |subject| {
        identities(
            &school,
            &Principal {
                subject: SubjectId::new(subject)?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            "2026-09-01T08:30:00.000Z".parse().unwrap(),
        )
    };
    let teacher = discover("t-account")?;
    assert_eq!(
        implicit_identity(teacher.clone(), false)?.kind,
        Kind::Teacher
    );
    assert!(matches!(
        implicit_identity(teacher, true),
        Err(Error::Forbidden)
    ));
    let mixed = discover("owner")?;
    assert_eq!(implicit_identity(mixed.clone(), true)?.kind, Kind::Staff);
    assert!(matches!(
        implicit_identity(mixed, false),
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        implicit_identity(discover("unknown")?, false),
        Err(Error::Forbidden)
    ));
    Ok(())
}

#[edaya_foundation::scenario]
fn link_actor_subject_is_unique_school_scoped_and_discoverable() -> Result<()> {
    use edaya_platform::services::projections::ingest;
    use edaya_school::ports::read_models::SchoolChanges;
    use edaya_sqlite::platform::PlatformStore;
    let mut db = school();
    let id = SchoolId::new("eden")?;
    let path = "commands/link-actor-subject";
    let link = json!({"subjectId":"reviewer","staffMemberId":"review-staff"});
    for staff in ["review-staff", "other-staff"] {
        post(
            &mut db,
            "commands/register-staff-member",
            json!({"requestId":staff,"id":staff,"schoolId":"eden","sendAccountInvitation":false,"firstName":"Marks","lastName":"Reviewer",
                "isActive":true,"accountKind":"human","email":format!("{staff}@example.test")}),
        )?;
    }
    assert!(
        post(
            &mut db,
            path,
            json!({"subjectId":"reviewer","studentId":"s1","staffMemberId":"review-staff"})
        )
        .is_err()
    );
    assert!(
        post(
            &mut db,
            path,
            json!({"subjectId":"reviewer","staffMemberId":"missing"})
        )
        .is_err()
    );
    let result = post(&mut db, path, link.clone())?;
    assert_eq!(result["kind"], "staff");
    assert_eq!(result["entity"]["subjectId"], "reviewer");
    assert_eq!(post(&mut db, path, link)?, result);
    assert!(matches!(
        post(
            &mut db,
            path,
            json!({"subjectId":"other","staffMemberId":"review-staff"})
        ),
        Err(Error::Conflict("ACTOR_SUBJECT_ALREADY_LINKED", _))
    ));
    assert!(matches!(
        post(
            &mut db,
            path,
            json!({"subjectId":"reviewer","staffMemberId":"other-staff"})
        ),
        Err(Error::Conflict("SUBJECT_ID_ALREADY_LINKED", _))
    ));
    let school = Store::open(FixtureSql(&db), &id)?;
    let platform = platform_db();
    let index = PlatformStore::new(FixtureSql(&platform));
    let now: Instant = "2026-09-01T08:30:00.000Z".parse().unwrap();
    for _ in 0..2 {
        ingest(&index, school.changes(&id)?.unwrap(), now)?;
    }
    let count: i64 = platform
        .query_row(
            "SELECT count(*) FROM membership_index WHERE subject='reviewer' AND school='eden'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json('[]')) WHERE actor='staff-id'",
        [],
    )
    .unwrap();
    assert!(matches!(
        post(
            &mut db,
            path,
            json!({"subjectId":"unprivileged","staffMemberId":"other-staff"})
        ),
        Err(Error::Forbidden)
    ));
    Ok(())
}

fn invitation_command(
    db: &Database,
    index: &edaya_sqlite::platform::PlatformStore<FixtureSql<'_>>,
    school: &SchoolId,
    now: Instant,
    path: &str,
    body: Value,
) -> Result<Value> {
    let policy = edaya_platform::services::capabilities(index, school)?;
    edaya_http::with_delivery(
        &Store::open(FixtureSql(db), school)?,
        SchoolRequest {
            policy: Some(Box::new(policy)),
            school: school.clone(),
            actor: Some(ActorId::new("staff-id")?),
            kind: Some(Kind::Staff),
            year: None,
            principal: Principal {
                subject: SubjectId::new("owner")?,
                assurance: Assurance::Verified,
                teacher_scope: None,
            },
            path: format!("/core/commands/{path}"),
            method: "POST".into(),
            body,
        },
        now,
        Some("fixture-key"),
        edaya_school::domain::communications::DeliveryMethods {
            email: true,
            ..Default::default()
        },
    )
}

#[edaya_foundation::scenario]
fn teacher_registration_waits_for_an_explicit_invitation() -> Result<()> {
    use edaya_platform::services::capabilities;
    use edaya_school::{ports::onboarding::Local, services::onboarding::link};
    use edaya_sqlite::platform::PlatformStore;

    let platform = platform_db();
    let index = PlatformStore::new(FixtureSql(&platform));
    let db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    let now: Instant = "2026-09-01T08:30:00.000Z".parse().unwrap();
    assert!(capabilities(&index, &school)?.automatic_invitations);
    let command =
        |path: &str, body: Value| invitation_command(&db, &index, &school, now, path, body);
    let teacher = ActorId::new("new-teacher")?;
    let email = "teacher@example.test";
    let profile = json!({
        "id": teacher, "requestId": "create-teacher", "schoolId": school,
        "firstName": "Kat", "lastName": "Jones", "email": email
    });
    let created = command("register-teacher", profile.clone())?;
    assert!(repo.latest(Kind::Teacher, &teacher)?.is_none());
    assert!(repo.unpublished_invites()?.is_empty());

    let sent = command(
        "send-account-invitation",
        json!({"kind":"teacher","targetId":teacher,"contactChannel":"email","contactValue":email}),
    )?;
    assert_eq!(command("register-teacher", profile)?, created);
    let first = sent["invitation"]["id"].as_str().unwrap();
    let routes = repo.unpublished_invites()?;
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].id, first);
    assert!(link::review(&repo, first, true, now)?.is_some());

    let resent = command("resend-account-invitation", json!({"invitationId":first}))?;
    let second = resent["invitation"]["id"].as_str().unwrap();
    assert_ne!(first, second);
    assert!(link::review(&repo, first, true, now)?.is_none());
    assert!(link::review(&repo, second, true, now)?.is_some());
    Ok(())
}

#[edaya_foundation::scenario]
fn inviting_an_imported_guardian_opens_the_access_until_staff_close_it() -> Result<()> {
    use edaya_sqlite::platform::PlatformStore;

    let platform = platform_db();
    let index = PlatformStore::new(FixtureSql(&platform));
    let db = school();
    db.execute_batch(
        "UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner');
        UPDATE guardians SET doc=json_remove(json_set(doc,'$.hasAccess',json('false')),'$.subjectId') WHERE id='guardian-id';",
    )
    .unwrap();
    let school = SchoolId::new("eden")?;
    let now: Instant = "2026-09-01T08:30:00.000Z".parse().unwrap();
    let command =
        |path: &str, body: Value| invitation_command(&db, &index, &school, now, path, body);
    let access = || {
        db.query_row(
            "SELECT doc->>'$.hasAccess' FROM guardians WHERE id='guardian-id'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    let invite = json!({"kind":"guardian","targetId":"guardian-id","contactChannel":"email","contactValue":"parent@example.test"});
    let mut refused = invite.clone();
    refused["contactValue"] = json!("not an address");
    assert!(command("send-account-invitation", refused).is_err());
    assert_eq!(access(), 0);
    command("send-account-invitation", invite)?;
    assert_eq!(access(), 1);
    command(
        "update-guardian-profile",
        json!({"guardianId":"guardian-id","hasAccess":false}),
    )?;
    assert_eq!(access(), 0);
    Ok(())
}

#[edaya_foundation::scenario]
fn staff_and_guardian_registration_keep_automatic_invitations() -> Result<()> {
    use edaya_school::ports::onboarding::Local;
    use edaya_sqlite::platform::PlatformStore;

    let platform = platform_db();
    let index = PlatformStore::new(FixtureSql(&platform));
    let db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    let school = SchoolId::new("eden")?;
    let repo = Store::open(FixtureSql(&db), &school)?;
    let now: Instant = "2026-09-01T08:30:00.000Z".parse().unwrap();
    for (path, kind, id) in [
        ("register-staff-member", Kind::Staff, "new-staff"),
        ("register-guardian", Kind::Guardian, "new-guardian"),
    ] {
        invitation_command(
            &db,
            &index,
            &school,
            now,
            path,
            json!({
                "id": id, "requestId": id, "schoolId": school,
                "firstName": "Sam", "lastName": "Jones", "email": format!("{id}@example.test")
            }),
        )?;
        assert!(repo.latest(kind, &ActorId::new(id)?)?.is_some());
    }
    assert_eq!(repo.unpublished_invites()?.len(), 2);
    Ok(())
}

#[edaya_foundation::scenario]
fn profile_invitation_rolls_back_with_registration_and_late_index_writes_cannot_reopen_it() {
    use edaya_school::{ports::onboarding::Local, services::onboarding::link};
    use edaya_sqlite::platform::PlatformStore;
    let platform = platform_db();
    let index = PlatformStore::new(FixtureSql(&platform));
    let mut db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner');
       CREATE TRIGGER abort_delivery BEFORE INSERT ON profile_invitations BEGIN SELECT raise(ABORT,'no delivery'); END;").unwrap();
    let id = SchoolId::new("eden").unwrap();
    let now: Instant = "2026-09-01T08:30:00.000Z".parse().unwrap();
    let issue = |db: &mut Database| -> Result<Value> {
        edaya_foundation::atomic(db, |tx| {
            let result = invitation_command(
                tx,
                &index,
                &id,
                now,
                "register-guardian",
                json!({
                    "id": "new-offer", "requestId": "request", "schoolId": "eden",
                    "firstName": "Kat", "lastName": "Jones", "email": "recipient@example.test",
                    "sendAccountInvitation": true
                }),
            )?;
            Ok(result)
        })
    };
    assert_eq!(issue(&mut db), Err(Error::Storage));
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM guardians WHERE id='new-offer'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    db.execute_batch("DROP TRIGGER abort_delivery").unwrap();
    assert_eq!(issue(&mut db).unwrap(), issue(&mut db).unwrap());
    let local = Store::open(FixtureSql(&db), &id).unwrap();
    let dirty = local.unpublished_invites().unwrap();
    assert_eq!(dirty.len(), 1);
    let route = &dirty[0];
    let key = edaya_http::invitation::Security(Some("fixture-key"));
    let work = link::claim(&local, &route.id, &key, now).unwrap().unwrap();
    assert!(
        !serde_json::to_string(route)
            .unwrap()
            .contains("recipient@example.test")
    );
    assert!(link::claim(&local, &route.id, &key, now).unwrap().is_none());
    assert!(local.envelope(&route.id).unwrap().is_none());
    assert!(
        !db.query_row("SELECT doc FROM profile_invitations", [], |r| r
            .get::<_, String>(0))
            .unwrap()
            .contains(&work.token)
    );
    local.confirm_invites(&dirty).unwrap();
    assert_eq!(local.unpublished_invites().unwrap().len(), 1);
    let expiry = local.invite(&route.id).unwrap().unwrap().expires_at;
    assert!(
        link::review(&local, &route.id, true, expiry)
            .unwrap()
            .is_none()
    );
    let mut current = local.invite(&route.id).unwrap().unwrap();
    current.mark_revoked().unwrap();
    local.update_invite(&current).unwrap();
    let updated = local.unpublished_invites().unwrap();
    index.publish_invites(&id, &updated).unwrap();
    index.publish_invites(&id, &dirty).unwrap();
    assert!(index.queued_invites().unwrap().is_empty());
    assert!(
        index
            .invitation_schools(std::slice::from_ref(&route.contact), None, now)
            .unwrap()
            .is_empty()
    );
    local.confirm_invites(&updated).unwrap();
    assert!(local.unpublished_invites().unwrap().is_empty());
}

#[edaya_foundation::scenario]
fn school_provision_recovers_between_commits_and_writes_one_curriculum() -> Result<()> {
    use edaya_http::{onboarding as api, platform::PlatformRequest};
    use edaya_platform::domain::onboarding::{
        Admission,
        claims::Acceptance,
        invitation::{Action, Change, Command, Issue, Purpose},
    };
    use edaya_platform::{
        ports::{
            Tenants,
            onboarding::{Admissions, InvitationStore},
        },
        services::onboarding::{claims, invitation::Invitations},
    };
    use edaya_sqlite::platform::PlatformStore;
    fn clock() -> Instant {
        "2026-10-31T08:30:00.000Z".parse().unwrap()
    }
    let platform = platform_db();
    let repo = PlatformStore::new(FixtureSql(&platform));
    let principal = |id: &str| Principal {
        subject: SubjectId::new(id).unwrap(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    };
    let vault = edaya_http::invitation::Security(Some("test"));
    let admin = Invitations::open(&repo, &principal("auditor"), None, true, clock())?;
    let issue = admin.execute(
        Command::Issue(Issue {
            email: "creator@example.test".into(),
            request_id: "initial".into(),
            locale: Default::default(),
            retain_outgoing_staff: false,
        }),
        &vault,
    )?;
    let owner = principal("creator");
    claims::accept(
        &repo,
        Acceptance {
            id: issue.id.clone(),
            request_id: "accepted".into(),
            subject_id: owner.subject.clone(),
            version: 1,
        },
        clock(),
    )?;
    let school = SchoolId::new("2509ca50-6bd8-473e-8803-98ec1aaedbd0")?;
    let command = json!({"schoolId":school,"requestId":"fc03c653-fd66-40ea-b9fa-67d41a66bbd7","creationInvitationId":issue.id,
        "school":{"name":"Replay","city":"Abidjan","timeZone":"Africa/Abidjan","country":"CI","academicYearLabel":"2026-2027","academicYearStart":"2026-09-01","academicYearEnd":"2027-07-03","periodType":"trimester","periods":[{"label":"T1","start":"2026-09-01","end":"2026-12-19"}]},
        "structure":{"templates":["ci-college"],"levels":[{"gradeLevelId":"ci-college:4EME","classCount":2,"capacity":30}]},
        "invites":[{"email":"marie.nina@example.org","role":"cpe"}]});
    let submission = api::submission("/core/onboarding/provision", command)?;
    let operation = |path: &str, body: Value| {
        api::administration(
            &repo,
            PlatformRequest {
                path: path.into(),
                body,
                principal: owner.clone(),
                method: "POST".into(),
            },
            clock(),
        )
    };
    let reserve = || {
        operation(
            "internal-admission",
            json!({"email":"creator@example.test","command":submission.command,"digest":submission.digest}),
        )
    };
    let approval = reserve()?;
    let plan: Admission = serde_json::from_value(approval[0].clone()).unwrap();
    let admitted = repo
        .invitation(&issue.id, Purpose::CreationInvitation)?
        .unwrap();
    assert!(
        admin
            .execute(
                Command::Act(Change {
                    id: issue.id.clone(),
                    request_id: "revoke".into(),
                    revision: admitted.revision,
                    action: Action::Revoke
                }),
                &vault
            )
            .is_err()
    );
    let mut db = Database::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(SCHEMA).unwrap();
    db.execute_batch("CREATE TRIGGER fail_last BEFORE INSERT ON provisioning_receipts BEGIN SELECT raise(ABORT,'disk failure'); END;").unwrap();
    let send = |db: &mut Database| -> Result<Value> {
        edaya_foundation::atomic(db, |tx| {
            let local = Store::for_setup(FixtureSql(tx), &school)?;
            let req = SchoolRequest {
                school: school.clone(),
                principal: owner.clone(),
                kind: None,
                actor: None,
                year: None,
                policy: Some(serde_json::from_value(approval[1].clone()).unwrap()),
                method: "POST".into(),
                path: "internal-provision".into(),
                body: json!([plan, submission]),
            };
            let result = api::setup(&local, req, Some("fixture-key"), true, clock)?;
            Ok(result)
        })
    };
    assert_eq!(send(&mut db), Err(Error::Storage));
    let count = |db: &Database, table: &str| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    for table in [
        "school",
        "years",
        "subjects",
        "permission_assignments",
        "profile_invitations",
    ] {
        assert_eq!(count(&db, table), 0)
    }
    db.execute_batch("DROP TRIGGER fail_last").unwrap();
    let mut original = send(&mut db)?;
    assert!(repo.tenant(&school)?.is_none());
    assert_eq!(reserve()?, approval);
    let retried = send(&mut db)?;
    original["result"]["replayed"] = json!(true);
    assert_eq!(original, retried);
    for (table, n) in [
        ("school", 1),
        ("staff_members", 2),
        ("classes", 2),
        ("academic_periods", 1),
        ("subject_matters", 98),
        ("class_subject_matters", 196),
        ("report_modules", 3),
        ("grade_scales", 1),
        ("permission_assignments", 11),
        ("profile_invitations", 1),
        ("provisioning_receipts", 1),
    ] {
        assert_eq!(count(&db, table), n, "{table}")
    }
    let publish = || operation("internal-publish-school", json!([plan, retried]));
    assert_eq!(publish()?, publish()?);
    assert!(repo.tenant(&school)?.unwrap().onboarding_completed);
    assert!(repo.reservation(None, Some(&school))?.is_none());
    assert_eq!(count(&platform, "integrations"), 1);
    platform
        .execute(
            "UPDATE tenants SET doc=json_set(doc,'$.policy.active',json('false')) WHERE id=?",
            [school.as_str()],
        )
        .unwrap();
    assert_eq!(reserve(), Err(Error::Suspended));
    Ok(())
}
