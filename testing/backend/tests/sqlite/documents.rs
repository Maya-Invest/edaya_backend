mod issuance;

use super::*;
use edaya_school::{
    ports::documents::{Documents, Files},
    services::documents::{claim, finish},
};

// Use an issued certificate so the test exercises the same projection updates as a render.
fn certificates(count: usize) -> Database {
    let mut db = school();
    enroll(&mut db);
    post(&mut db,"commands/request-document-issuance",json!({
        "id":"initial", "requestId":"first", "sourceId":"e1", "templateKey":"schooling-certificate.v1"
    })).unwrap();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let work = claim(&repo, now).unwrap().unwrap();
    let mut file = work.file.clone();
    file.size_bytes = 235;
    file.checksum = Some("a".repeat(64));
    assert!(finish(&repo, work, Ok(file.clone()), now).unwrap());
    let mut packet = repo.packet("initial").unwrap().unwrap();
    packet.projection.transition("void");
    repo.write_packet(&packet).unwrap();
    // Insert in reverse order. History uses insertion order, family pages use ID order.
    packet.projection.transition("ready");
    for i in (1..=count).rev() {
        let id = format!("paper-{i:02}");
        file.id = format!("file-{i:02}");
        file.owner_id = id.clone();
        file.storage_key = format!("eden/{id}.pdf");
        repo.bind_document(&file).unwrap();
        packet.projection.id = id;
        packet.projection.artifact_attachment_id = Some(file.id.clone());
        repo.write_packet(&packet).unwrap();
    }
    db
}

#[edaya_foundation::scenario]
fn family_papers_bind_the_cursor_to_the_child_and_skip_retired_papers() {
    let db = certificates(62);
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    for (id, status) in [("paper-02", "void"), ("paper-34", "superseded")] {
        let mut packet = repo.packet(id).unwrap().unwrap();
        packet.projection.transition(status);
        repo.write_packet(&packet).unwrap();
    }
    let page = |student: &str, cursor: Value| {
        family_read(
            &db,
            "guardian/child/papers",
            json!({"studentId":student,"academicYearId":"y1","cursor":cursor}),
            "y1",
        )
    };
    let first = page("s1", Value::Null).unwrap();
    let items = first["items"].as_array().unwrap();
    assert_eq!(items.len(), 30);
    assert_eq!(items[0]["id"], "paper-01");
    assert_eq!(items[29]["id"], "paper-31");
    assert!(items.iter().all(|v| v.as_object().unwrap().len() == 5
        && v["status"] == "ready"
        && v.get("artifactAttachmentId").is_none()));
    let cursor = &first["nextCursor"];
    assert!(cursor.is_string());
    let last = page("s1", cursor.clone()).unwrap();
    assert_eq!(last["items"].as_array().unwrap().len(), 30);
    assert_eq!(last["items"][0]["id"], "paper-32");
    assert_eq!(last["items"][29]["id"], "paper-62");
    assert!(last["nextCursor"].is_null());
    assert!(matches!(page("s2", cursor.clone()), Err(Error::Invalid(_))));
    assert!(matches!(page("s1", json!("bad")), Err(Error::Invalid(_))));
    assert_eq!(page("s3", Value::Null), Err(Error::Forbidden));
    assert_eq!(page("s2", Value::Null).unwrap()["items"], json!([]));
}

#[edaya_foundation::scenario]
fn bundle_preserves_duplicates_and_rejects_missing_mismatched_or_detached_files() {
    let db = certificates(3);
    let grant = |ids: Value| {
        family_read(
            &db,
            "queries/grant-document-bundle-download",
            json!({"issuanceIds":ids}),
            "y1",
        )
    };
    let response = grant(json!(["paper-03", "paper-01", "paper-03"])).unwrap();
    let files = response["Papers"][0].as_array().unwrap();
    assert_eq!(
        files
            .iter()
            .map(|v| v["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["file-03", "file-01", "file-03"]
    );
    assert_eq!(response["Papers"][1], true);
    assert_eq!(grant(json!(["paper-01", "missing"])), Err(Error::Forbidden));
    assert!(matches!(grant(json!([])), Err(Error::Invalid(_))));
    assert!(matches!(
        grant(json!(vec!["paper-01"; 51])),
        Err(Error::Invalid(_))
    ));
    db.execute_batch(
        "UPDATE attachments SET doc=json_set(doc,'$.ownerId','paper-01') WHERE id='file-02';",
    )
    .unwrap();
    assert_eq!(
        grant(json!(["paper-01", "paper-02"])),
        Err(Error::Forbidden)
    );
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    repo.detach("file-01", "2026-09-01T09:00:00Z".parse().unwrap())
        .unwrap();
    assert_eq!(
        grant(json!(["paper-03", "paper-01"])),
        Err(Error::Forbidden)
    );
    db.execute("DELETE FROM guardian_links WHERE student='s1'", [])
        .unwrap();
    assert_eq!(grant(json!(["paper-03"])), Err(Error::Forbidden));
}

#[edaya_foundation::scenario]
fn document_history_preserves_order_and_applies_all_filters() {
    let mut db = certificates(3);
    let q = json!({"studentId":"s1","academicYearId":"y1","classGroupId":"a","sourceId":"e1",
        "templateKey":"schooling-certificate.v1","status":"ready"});
    let rows = post(&mut db, "queries/list-document-issuances", q.clone()).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 3);
    assert_eq!(rows[0]["id"], "paper-03");
    assert_eq!(
        post(&mut db, "entities/document-issuances/list", q.clone()).unwrap(),
        rows
    );
    let nested = json!({"studentId":"s1","$or":[{"id":"paper-02"},{"id":"paper-03"}],
        "$orderBy":[{"field":"id","direction":"asc"}],"$limit":1});
    assert_eq!(
        post(&mut db, "entities/document-issuances/list", nested).unwrap()[0]["id"],
        "paper-02"
    );
    for field in [
        "studentId",
        "academicYearId",
        "classGroupId",
        "sourceId",
        "templateKey",
        "status",
    ] {
        let mut other = q.clone();
        other[field] = json!("other");
        assert_eq!(
            post(&mut db, "queries/list-document-issuances", other).unwrap(),
            json!([]),
            "{field}"
        );
    }
}

#[edaya_foundation::scenario]
fn child_photo_prefers_pending_and_never_discloses_another_guardians_review() {
    let db = certificates(2);
    let photo = || {
        family_read(
            &db,
            "guardian/child/photo",
            json!({"studentId":"s1","academicYearId":"y1"}),
            "y1",
        )
        .unwrap()["decision"]
            .clone()
    };
    let add = |id: &str, status: &str, guardian: &str| {
        let row = json!({"id":id,"schoolId":"eden","studentId":"s1","attachmentId":"file-01",
            "submitterGuardianId":guardian,"status":status,"version":1,"rejectionReason":"retry",
            "createdAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z"});
        db.execute(
            "INSERT INTO photo_submissions(id,doc) VALUES(?,?)",
            [id, &row.to_string()],
        )
        .unwrap();
    };
    add("a", "rejected", "guardian-id");
    assert_eq!(photo(), json!({"status":"rejected","reason":"retry"}));
    add("b", "approved", "guardian-id");
    assert_eq!(photo(), json!({"status":"none"}));
    add("c", "rejected", "other");
    assert_eq!(photo(), json!({"status":"none"}));
    add("d", "pending", "other");
    assert_eq!(photo(), json!({"status":"pending","ownSubmission":null}));
}
