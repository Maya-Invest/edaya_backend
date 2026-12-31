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

fn store_file(db: &Database, id: &str, owner: &str, purpose: &str) {
    let doc = json!({
        "id":id,"schoolId":"eden","ownerKind":"any","ownerId":owner,"purpose":purpose,
        "fileName":"image.png","storageKey":format!("files/{id}"),"mimeType":"image/png",
        "sizeBytes":10,"status":"ready","uploadedById":"staff-id","createdAt":"2026-09-01T00:00:00Z"
    });
    db.execute(
        "INSERT INTO attachments(id,doc) VALUES(?,?)",
        [id, &doc.to_string()],
    )
    .unwrap();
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
        let review = json!({"permission":"REPORT_CARD_REVIEW_COMMENTS","source":"manual","scopes":[{"kind":"school"}]});
        school
            .execute(
                "UPDATE profiles SET doc=json_insert(doc,'$.grants[#]',json(?)) WHERE actor='staff-id'",
                [review.to_string()],
            )
            .unwrap();
        for (id, owner, purpose) in IMAGES {
            store_file(&school, id, owner, purpose);
        }
        school
            .execute_batch(
                "UPDATE school SET doc=json_set(doc,'$.logoAttachmentId','logo');
                 UPDATE students SET doc=json_set(doc,'$.photoAttachmentId','portrait') WHERE id='s1';
                 UPDATE teachers SET doc=json_set(doc,'$.signatureAttachmentId','signature') WHERE id='teacher-id';",
            )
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
    let (source, target) = keys();
    let mut split = Split::ready();
    // Finished PDFs outnumber images. A year has no use for them.
    store_file(&split.school, "old-pdf", "old", "document.issuance");
    split.refresh();
    assert_eq!(files(&split.year), ["logo", "portrait", "signature"]);

    // A retired image stays listed until its file is gone, and is never printed.
    split
        .school
        .execute(
            "INSERT INTO detached_files(id,purge_after) VALUES('logo','2026-10-01T00:00:00Z')",
            [],
        )
        .unwrap();
    split.refresh();

    let driver = FixtureSql(&split.year);
    Partition::open(&driver, &target)
        .unwrap()
        .start_changes()
        .unwrap();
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
    let event = atomic(&split.year, |tx| {
        let driver = FixtureSql(tx);
        let year = Partition::open(&driver, &target)?;
        year.publish_changes(0)?;
        Ok(year.claim(0)?.unwrap().event)
    })
    .unwrap();
    atomic(&split.school, |tx| {
        Partition::open(&FixtureSql(tx), &source)?.project_changes(&event)
    })
    .unwrap();
    for document in [&bulletin, reprint] {
        assert_eq!(Split::queued_images(&split.school, document), images);
    }
    assert_eq!(count_rows(&split.school, "attachments"), 4);
}
