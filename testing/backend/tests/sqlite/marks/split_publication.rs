//! A bulletin is published by the year, but its images belong to the school.
//! The other suites keep every table in one database and cannot notice a year
//! reading something only School stores.
use edaya_foundation::atomic;
use edaya_sqlite::partition::{Key, Lease, Partition, WATCH};

use super::*;

const PUBLISH: &str = "commands/publish-report-card-result";
const IMAGES: [(&str, &str, &str); 3] = [
    ("logo", "eden", "school.logo"),
    ("portrait", "s1", "student.portrait"),
    ("signature", "teacher-id", "teacher.signature"),
];

struct Split {
    school: Database,
    year: Database,
}

fn keys() -> (Key, Key) {
    (
        Key::School("eden".into()),
        Key::SchoolYear("eden".into(), "y1".into()),
    )
}

/// Durable Objects cap one script. Split where the Worker does, between statements.
fn bootstrap(db: &Database, mut ddl: &str) {
    const LIMIT: usize = 64 * 1024;
    while ddl.len() > LIMIT {
        let at = ddl[..ddl.floor_char_boundary(LIMIT)]
            .rfind("\nCREATE ")
            .unwrap()
            + 1;
        db.execute_batch(&ddl[..at]).unwrap();
        ddl = &ddl[at..];
    }
    db.execute_batch(ddl).unwrap();
}

fn grant_staff(db: &Database, permission: &str) -> Result<()> {
    let grant = json!({"permission":permission,"source":"manual","scopes":[{"kind":"school"}]});
    db.execute(
        "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
        [grant.to_string()],
    )
    .map_err(|_| Error::Storage)?;
    Ok(())
}

fn store_file(db: &Database, id: &str, owner: &str, purpose: &str) -> Result<()> {
    let doc = json!({
        "id":id,"schoolId":"eden","ownerKind":"any","ownerId":owner,"purpose":purpose,
        "fileName":"image.png","storageKey":format!("files/{id}"),"mimeType":"image/png",
        "sizeBytes":10,"status":"ready","uploadedById":"staff-id","createdAt":"2026-09-01T00:00:00Z"
    });
    db.execute(
        "INSERT INTO attachments(id,doc) VALUES(?,?)",
        [id, &doc.to_string()],
    )
    .map_err(|_| Error::Storage)?;
    Ok(())
}

fn queued(db: &Database) -> String {
    db.query_row("SELECT id FROM documents", [], |row| row.get(0))
        .unwrap()
}

impl Split {
    /// A draft ready to publish, for a student, a teacher and a school that all have an image.
    fn ready() -> Self {
        let (source, target) = keys();
        let mut school = report_db();
        bootstrap(&school, source.owner().schema());
        bootstrap(&school, WATCH);
        run_grading(&mut school);
        post(
            &mut school,
            "commands/generate-report-card-result",
            json!({"studentId":"s1","periodId":"p1","id":"report"}),
        )
        .unwrap();
        atomic(&school, |tx| {
            grant_staff(tx, "REPORT_CARD_REVIEW_COMMENTS")?;
            for (id, owner, purpose) in IMAGES {
                store_file(tx, id, owner, purpose)?;
            }
            tx.execute_batch(
                "UPDATE school SET doc=json_set(doc,'$.logoAttachmentId','logo');
                 UPDATE students SET doc=json_set(doc,'$.photoAttachmentId','portrait') WHERE id='s1';
                 UPDATE teachers SET doc=json_set(doc,'$.signatureAttachmentId','signature') WHERE id='teacher-id';",
            )
            .map_err(|_| Error::Storage)
        })
        .unwrap();
        let year = Database::open_in_memory().unwrap();
        year.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        bootstrap(&year, target.owner().schema());
        Self { school, year }
    }

    /// What the Worker does before serving a request without a current lease.
    fn refresh(&self) -> Value {
        let (source, target) = keys();
        let (initial, base) = {
            let driver = FixtureSql(&self.year);
            let year = Partition::open(&driver, &target).unwrap();
            assert!(!year.pending_changes().unwrap());
            (!year.initialized().unwrap(), year.versions().unwrap())
        };
        let reply = atomic(&self.school, |tx| {
            Partition::open(&FixtureSql(tx), &source)?
                .subscribe_school(&target, initial, &base, 0)?
                .ok_or(Error::Storage)
        })
        .unwrap();
        atomic(&self.year, |tx| {
            let driver = FixtureSql(tx);
            let year = Partition::open(&driver, &target)?;
            let marker = Lease {
                ticket: reply.ticket.clone(),
                payload: json!(true),
            };
            assert!(year.install(&marker, 0)?);
            year.install_school(&reply.payload)
        })
        .unwrap();
        reply.payload["tables"].clone()
    }

    fn track_publication(&self) {
        let (_, target) = keys();
        atomic(&self.year, |tx| {
            Partition::open(&FixtureSql(tx), &target)?.start_changes()
        })
        .unwrap();
    }

    fn send_to_school(&self) {
        let (source, target) = keys();
        let event = atomic(&self.year, |tx| {
            let driver = FixtureSql(tx);
            let year = Partition::open(&driver, &target)?;
            year.publish_changes(0)?;
            Ok(year.claim(0)?.unwrap().event)
        })
        .unwrap();
        atomic(&self.school, |tx| {
            Partition::open(&FixtureSql(tx), &source)?.project_changes(&event)
        })
        .unwrap();
    }

    fn publish(&mut self) -> Result<Value> {
        post(
            &mut self.year,
            PUBLISH,
            json!({"id":"report","periodId":"p1","studentId":"s1","reviewedDraftVersion":2,
                "reviewedGradingRevision":1,"reviewedReportConfigurationRevision":0}),
        )
    }

    /// Where the PDF renderer will read each image of the queued bulletin.
    fn queued_images(db: &Database, document: &str) -> Value {
        let doc: String = db
            .query_row("SELECT doc FROM documents WHERE id=?", [document], |row| {
                row.get(0)
            })
            .unwrap();
        let doc: Value = serde_json::from_str(&doc).unwrap();
        let mut files = json!({});
        for (field, file) in doc["assets"].as_object().unwrap() {
            files[field] = file["storageKey"].clone();
        }
        files
    }
}

fn files(db: &Database) -> Vec<String> {
    let ids: String = db
        .query_row(
            "SELECT json_group_array(id ORDER BY id) FROM attachments",
            [],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str(&ids).unwrap()
}

#[edaya_foundation::scenario]
fn a_year_publishes_a_bulletin_with_images_stored_by_the_school() {
    let mut split = Split::ready();
    // Finished PDFs outnumber images. A year has no use for them.
    atomic(&split.school, |tx| {
        store_file(tx, "old-pdf", "old", "document.issuance")
    })
    .unwrap();
    split.refresh();
    assert_eq!(files(&split.year), ["logo", "portrait", "signature"]);

    // A retired image stays listed until its file is gone, and is never printed.
    atomic(&split.school, |tx| {
        tx.execute(
            "INSERT INTO detached_files(id,purge_after) VALUES('logo','2026-10-01T00:00:00Z')",
            [],
        )
        .map_err(|_| Error::Storage)?;
        Ok(())
    })
    .unwrap();
    split.refresh();

    split.track_publication();
    let published = split.publish().unwrap();
    assert_eq!(published["status"], "published");
    let images = json!({"photoUrl":"files/portrait","teacher:teacher-id":"files/signature"});
    let bulletin = queued(&split.year);
    assert_eq!(Split::queued_images(&split.year, &bulletin), images);

    // A comment correction reprints the bulletin through the same path.
    let version = post(
        &mut split.year,
        "entities/results/one",
        json!({"id":"report"}),
    )
    .unwrap()["version"]
        .clone();
    let asked = teacher_request(
        &mut split.year,
        "POST",
        "commands/request-teacher-correction",
        json!({"requestId":"ask","reason":"Add context","expectedVersion":version,"proposal":{
            "workflow":"report_comments","targetId":"report","teacherComment":"Shows initiative","sections":[]}}),
    )
    .unwrap();
    let approved = post(
        &mut split.year,
        "commands/approve-teacher-correction",
        json!({"requestId":"approve","correctionId":asked["id"],"expectedVersion":asked["version"],"confirmConsequences":true}),
    )
    .unwrap();
    let corrected = post(
        &mut split.year,
        "commands/publish-report-comment-correction",
        json!({"requestId":"reprint","correctionId":asked["id"],"expectedVersion":approved["version"]}),
    )
    .unwrap();
    let reprint = corrected["documentIssuanceId"].as_str().unwrap();
    assert_eq!(Split::queued_images(&split.year, reprint), images);

    // The school renders the queued bulletin from the change the year sends back.
    split.send_to_school();
    for document in [&bulletin, reprint] {
        assert_eq!(Split::queued_images(&split.school, document), images);
    }
    assert_eq!(count_rows(&split.school, "attachments"), 4);
}

#[edaya_foundation::scenario]
fn retrying_a_failed_bulletin_keeps_the_published_result_and_all_images() -> Result<()> {
    use edaya_school::services::documents::{claim, finish};

    let mut split = Split::ready();
    atomic(&split.school, |tx| {
        grant_staff(tx, "REPORT_CARD_EXPORT")?;
        for (id, purpose) in [
            ("crest", "school.crest"),
            ("stamp", "school.stamp"),
            ("head", "school.signature"),
        ] {
            store_file(tx, id, "eden", purpose)?;
        }
        tx.execute_batch(
            "UPDATE school SET doc=json_set(doc,'$.crestAttachmentId','crest','$.stampAttachmentId','stamp','$.signatureAttachmentId','head');",
        )
        .map_err(|_| Error::Storage)
    })?;
    split.refresh();
    split.track_publication();
    let published = split.publish()?;
    assert_eq!(split.publish()?, published);
    split.send_to_school();

    let db = &mut split.school;
    let now = "2026-09-01T08:31:00Z".parse().unwrap();
    let school = SchoolId::new("eden")?;
    let take = |db: &Database| atomic(db, |tx| claim(&Store::open(FixtureSql(tx), &school)?, now));
    let first = take(db)?.unwrap();
    let id = first.packet.projection.id.clone();
    assert_eq!(first.packet.projection.source_id, "report");
    assert!(!atomic(db, |tx| finish(
        &Store::open(FixtureSql(tx), &school)?,
        first,
        Err("DOCUMENT_ASSET_MISSING"),
        now
    ))?);
    let history = |db: &mut Database| {
        post(
            db,
            "queries/list-document-issuances",
            json!({"sourceId":"report"}),
        )
    };
    let failed = history(db)?;
    assert_eq!(failed[0]["status"], "failed");
    assert_eq!(failed[0]["familyDownload"], false);
    assert_eq!(failed[0]["failureCode"], "DOCUMENT_ASSET_MISSING");
    assert!(failed[0].get("artifactAttachmentId").is_none());
    let retry = json!({"requestId":"retry","issuanceId":id});
    for _ in 0..2 {
        let queued = post(db, "commands/retry-document-issuance", retry.clone())?;
        assert_eq!(queued["status"], "requested");
        assert_eq!(queued["id"], id);
    }

    let work = take(db)?.unwrap();
    let images: serde_json::Map<String, Value> = work
        .packet
        .assets
        .iter()
        .map(|(slot, file)| (slot.clone(), json!(file.storage_key)))
        .collect();
    assert_eq!(
        Value::Object(images),
        json!({
            "logoUrl":"files/logo","crestUrl":"files/crest","stampUrl":"files/stamp",
            "signatureUrl":"files/head","photoUrl":"files/portrait","teacher:teacher-id":"files/signature"
        })
    );
    let mut file = work.file.clone();
    assert_eq!(file.mime_type, "application/pdf");
    file.size_bytes = 235;
    file.checksum = Some("a".repeat(64));
    assert!(atomic(db, |tx| finish(
        &Store::open(FixtureSql(tx), &school)?,
        work,
        Ok(file.clone()),
        now
    ))?);
    let ready = history(db)?;
    assert_eq!(ready.as_array().unwrap().len(), 1);
    assert_eq!(ready[0]["id"], id);
    assert_eq!(ready[0]["status"], "ready");
    assert_eq!(ready[0]["familyDownload"], true);
    assert_eq!(ready[0]["artifactAttachmentId"], file.id);
    assert!(ready[0].get("failureCode").is_none());
    assert!(take(db)?.is_none());
    let result = post(db, "entities/results/one", json!({"id":"report"}))?;
    assert_eq!(result["status"], "published");
    assert_eq!(result["overallAverage"], 70.0);
    Ok(())
}
