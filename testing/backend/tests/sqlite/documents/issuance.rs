use super::*;

fn certificate(db: &mut Database) -> Result<Value> {
    post(
        db,
        "commands/request-document-issuance",
        json!({"id":"cert","requestId":"one","sourceId":"e1","templateKey":"schooling-certificate.v1"}),
    )
}

#[edaya_foundation::scenario]
fn document_history_entities_match_the_authorized_query() {
    let mut db = school();
    enroll(&mut db);
    certificate(&mut db).unwrap();
    let query = json!({"studentId":"s1"});
    let history = post(&mut db, "queries/list-document-issuances", query.clone()).unwrap();
    assert_eq!(history[0]["id"], "cert");
    assert_eq!(
        post(&mut db, "entities/document-issuances/one", query.clone()).unwrap(),
        history[0]
    );
    assert_eq!(
        post(&mut db, "entities/document-issuances/count", query.clone()).unwrap(),
        json!({"count":1})
    );
    assert_eq!(
        post(&mut db, "entities/document-issuances/list", query).unwrap(),
        history
    );
    assert_eq!(
        post(
            &mut db,
            "entities/document-issuances/list",
            json!({"studentId":"s2"})
        )
        .unwrap(),
        json!([])
    );
    assert_eq!(
        request(
            &mut db,
            "GET",
            "entities/document-issuances/cert",
            json!({})
        )
        .unwrap(),
        history[0]
    );
}

#[edaya_foundation::scenario]
fn numbering_rollback_render_lease_recovery_and_late_acknowledgements() {
    use edaya_school::{
        ports::documents::Documents,
        services::documents::{claim, finish},
    };
    let mut db = school();
    enroll(&mut db);
    db.execute_batch("CREATE TRIGGER issue_unavailable BEFORE INSERT ON command_outbox WHEN NEW.event='document.render' BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    assert_eq!(certificate(&mut db), Err(Error::Storage));
    db.execute_batch("DROP TRIGGER issue_unavailable").unwrap();
    let result = certificate(&mut db).unwrap();
    assert_eq!(result["number"], "SCHOOLIN-2026-2027-000001");
    assert_eq!(certificate(&mut db).unwrap(), result);
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let later = "2026-09-01T08:32:01Z".parse().unwrap();
    let initial = claim(&repo, now).unwrap().unwrap();
    assert!(claim(&repo, now).unwrap().is_none());
    let recovered = claim(&repo, later).unwrap().unwrap();
    assert_ne!(initial.file.storage_key, recovered.file.storage_key);
    let stale = initial.file.storage_key.clone();
    assert!(!finish(&repo, initial, Err("failed"), later).unwrap());
    assert_eq!(
        repo.packet("cert").unwrap().unwrap().projection.status,
        "rendering"
    );
    let mut file = recovered.file.clone();
    file.size_bytes = 238;
    file.checksum = Some("a".repeat(64));
    assert!(finish(&repo, recovered.clone(), Ok(file), later).unwrap());
    assert!(!finish(&repo, recovered, Err("failed"), later).unwrap());
    use edaya_school::{ports::documents::Files, services::documents::files::due};
    let id = SchoolId::new("eden").unwrap();
    let (key, after) = due(&repo, &id).unwrap().unwrap();
    assert_eq!(key, stale);
    assert!(after > later);
    assert_eq!(
        due(&repo, &SchoolId::new("other").unwrap()),
        Err(Error::Forbidden)
    );
    repo.disposed(&key).unwrap();
    assert!(due(&repo, &id).unwrap().is_none());
    assert_eq!(count_rows(&db, "family_papers WHERE id='cert'"), 1);
    assert_eq!(
        repo.packet("cert").unwrap().unwrap().projection.status,
        "ready"
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM attachments", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[edaya_foundation::scenario]
fn invalid_render_lease_is_a_storage_failure() {
    use edaya_application::documents;
    let mut db = school();
    enroll(&mut db);
    certificate(&mut db).unwrap();
    let school = SchoolId::new("eden").unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let claim = || {
        edaya_foundation::atomic(&db, |tx| {
            let repo = Store::open(FixtureSql(tx), &school).unwrap();
            documents::claim(&repo, now)
        })
    };
    assert!(matches!(claim(), Ok(documents::Claim::Acquired(_))));

    for sql in [
        "UPDATE documents SET doc=json_remove(doc,'$.lease') WHERE id='cert'",
        "UPDATE documents SET doc=json_set(doc,'$.lease',NULL) WHERE id='cert'",
        "UPDATE documents SET doc=json_set(doc,'$.lease','invalid') WHERE id='cert'",
    ] {
        db.execute_batch(sql).unwrap();
        assert!(matches!(claim(), Err(Error::Storage)), "{sql}");
    }
}

#[edaya_foundation::scenario]
fn stale_source_during_render_does_not_bind_a_pdf() {
    use edaya_school::{
        ports::documents::Documents,
        services::documents::{claim, finish},
    };
    let mut db = school();
    enroll(&mut db);
    certificate(&mut db).unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let work = claim(&repo, now).unwrap().unwrap();
    db.execute(
        "UPDATE students SET doc=json_set(doc,'$.firstName','Changed') WHERE id='s1'",
        [],
    )
    .unwrap();
    let mut file = work.file.clone();
    file.size_bytes = 256;
    file.checksum = Some("a".repeat(64));
    assert!(!finish(&repo, work, Ok(file), now).unwrap());
    let failed = repo.packet("cert").unwrap().unwrap().projection;
    assert_eq!(failed.status, "failed");
    assert_eq!(
        failed.failure_code.as_deref(),
        Some("DOCUMENT_SOURCE_CHANGED")
    );
    assert!(failed.artifact_attachment_id.is_none());
    assert_eq!(
        db.query_row("SELECT count(*) FROM attachments", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[edaya_foundation::scenario]
fn document_link_binds_the_principal_scope_storage_key_method_and_expiry() {
    use edaya_http::files::{Effect, Links};
    use edaya_school::services::documents::claim;
    let mut db = school();
    enroll(&mut db);
    certificate(&mut db).unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let work = claim(&repo, now).unwrap().unwrap();
    let req = SchoolRequest {
        policy: school_policy(),
        school: SchoolId::new("eden").unwrap(),
        method: "POST".into(),
        path: "/core/queries/grant-document-download".into(),
        principal: Principal {
            subject: SubjectId::new("owner").unwrap(),
            assurance: Assurance::Verified,
            teacher_scope: None,
        },
        kind: Some(Kind::Staff),
        actor: Some(ActorId::new("staff-id").unwrap()),
        year: Some(YearId::new("y1").unwrap()),
        body: json!({}),
    };
    let keys = Links::new(&"a".repeat(32)).unwrap();
    let href = keys
        .grant(
            "https://example.test",
            &req,
            Effect::Download(work.file.clone()),
            now,
        )
        .unwrap();
    let raw = href["downloadUrl"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let opened = keys.open("GET", raw, now).unwrap();
    assert_eq!(opened.actor, req.actor);
    assert_eq!(opened.kind, req.kind);
    assert_eq!(opened.year, req.year);
    assert_eq!(opened.school, req.school);
    assert_eq!(opened.principal.subject, req.principal.subject);
    assert_eq!(opened.body["key"], work.file.storage_key);
    assert!(keys.open("PUT", raw, now).is_err());
    assert!(
        keys.open("GET", raw, "2026-09-01T08:46:00Z".parse().unwrap())
            .is_err()
    );
    assert!(
        Links::new(&"b".repeat(32))
            .unwrap()
            .open("GET", raw, now)
            .is_err()
    );
}
