use super::*;
use edaya_school::ports::imports::Imports;

fn submit(
    db: &mut Database,
    id: &Value,
    rows: Value,
    revision: &str,
    file: Option<&Value>,
) -> Result<Value> {
    let mut input = json!({"batchId":id["batchId"],"type":"students","fileName":"names.csv"});
    if let Some(file) = file {
        input["fileId"] = file["fileId"].clone();
    }
    let reservation = post(db, "internal-import-authorization", input.clone())?;
    post(
        db,
        "internal-import-parsed",
        json!({"input":input,
        "parsed":{"headers":["row_id","source_id","identifier","first_name","last_name"],"rows":rows},
        "revisionId":reservation,"sha256":revision}),
    )
}

#[edaya_foundation::scenario]
fn late_chunk_failure_rolls_back_sources_revisions_and_progress() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    let rows=Value::Array((0..260).map(|i|json!({
        "row":i+2,"cells":[null,format!("source-{}",i%259),format!("N{i}"),"Anna","Kouamé"]
    })).collect());
    db.execute_batch(
        "CREATE TRIGGER fail_chunk BEFORE INSERT ON import_rows
        WHEN NEW.doc->>'$.source.row'=258 BEGIN SELECT RAISE(ABORT,'forced'); END;",
    )
    .unwrap();
    assert_eq!(
        submit(&mut db, &id, rows.clone(), "r1", None),
        Err(Error::Storage)
    );
    let status = post(&mut db, "imports/status", id.clone()).unwrap();
    assert_eq!(status["version"], 0);
    for table in ["import_sources", "import_files", "import_rows"] {
        let n: i64 = db
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "{table}");
    }
    db.execute_batch("DROP TRIGGER fail_chunk").unwrap();
    let file = submit(&mut db, &id, rows.clone(), "r1", None).unwrap();
    assert_eq!(file, submit(&mut db, &id, rows, "r1", None).unwrap());
    let status = post(&mut db, "imports/status", id.clone()).unwrap();
    assert_eq!(status["version"], 1);
    assert_eq!(status["counts"], json!({"pending":260}));
    assert!(status.get("rows").is_none() && status.get("files").is_none());
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden").unwrap()).unwrap();
    let rows = repo.import_rows(id["batchId"].as_str().unwrap()).unwrap();
    let same: Vec<_> = rows
        .iter()
        .filter(|r| r.source_key == "source:source-0")
        .collect();
    assert_eq!(same.len(), 2);
    assert_eq!(same[0].target_id, same[1].target_id);
    repo.bind_identity(same[0]).unwrap();
    let mut changed = same[1].clone();
    changed.target_id = "other".into();
    assert!(matches!(
        repo.reserve_identities(&[&changed]),
        Err(Error::Conflict("IMPORT_IDENTITY_CONFLICT", _))
    ));
}

#[edaya_foundation::scenario]
fn corrections_keep_row_ids_and_retire_only_the_replaced_file() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    let file = submit(
        &mut db,
        &id,
        json!([
            {"row":2,"cells":[null,"a","S1","Ana","A"]},
            {"row":3,"cells":[null,"b","S2","Bea","B"]}
        ]),
        "original",
        None,
    )
    .unwrap();
    let other = submit(
        &mut db,
        &id,
        json!([{"row":2,"cells":[null,"c","S3","Cam","C"]}]),
        "other",
        None,
    )
    .unwrap();
    let before = post(&mut db, "imports/detail", id.clone()).unwrap();
    let row = |key: &str| {
        before["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["sourceKey"] == key)
            .unwrap()
    };
    let a = row("source:a");
    let c = row("source:c");
    assert!(matches!(
        submit(
            &mut db,
            &id,
            json!([{"row":2,"cells":[c["id"],"a","S1","Ana","X"]}]),
            "bad",
            Some(&file)
        ),
        Err(Error::Conflict("IMPORT_ROW_ID_UNKNOWN", _))
    ));
    let updated = submit(
        &mut db,
        &id,
        json!([{"row":2,"cells":[a["id"],"a","S1","Anna","A"]}]),
        "fixed",
        Some(&file),
    )
    .unwrap();
    assert_eq!(updated["revision"], 2);
    let after = post(&mut db, "imports/detail", id.clone()).unwrap();
    let rows = after["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().any(|r| r["id"] == a["id"]
        && r["targetId"] == a["targetId"]
        && r["source"]["revisionId"] == updated["id"]));
    assert!(
        rows.iter()
            .any(|r| r["id"] == c["id"] && r["source"]["revisionId"] == other["id"])
    );
    assert_eq!(after["counts"], json!({"pending":2,"cancelled":1}));
    let report = post(
        &mut db,
        "imports/report",
        json!({"batchId":id["batchId"],"fileId":file["fileId"],"format":"csv"}),
    )
    .unwrap();
    assert_eq!(report["rows"].as_array().unwrap().len(), 1);
    assert_eq!(report["rows"][0][0], a["id"]);
    let status = post(&mut db, "imports/status", id).unwrap();
    assert_eq!(status["counts"], after["counts"]);
    assert_eq!(status["version"], 3);
}

#[edaya_foundation::scenario]
fn progress_and_history_obey_detail_permissions() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name"],
        json!([["S1", "Ana", "A"]]),
    );
    let hidden = |db: &mut Database| {
        for action in ["imports/status", "imports/detail"] {
            assert_eq!(post(db, action, id.clone()), Err(Error::Forbidden));
        }
        assert_eq!(
            post(db, "imports/history", json!({})).unwrap()["batches"],
            json!([])
        );
    };
    db.execute_batch("UPDATE import_batches SET doc=json_set(doc,'$.createdByStaffId','other')")
        .unwrap();
    hidden(&mut db);
    db.execute_batch("UPDATE import_rows SET doc=json_set(doc,'$.targetId','s1','$.result',json_object('studentsRegistered',1,'note','x'))").unwrap();
    let status = post(&mut db, "imports/status", id.clone()).unwrap();
    assert_eq!(
        status["counts"],
        json!({"pending":1,"studentsRegistered":1})
    );
    assert_eq!(
        post(&mut db, "imports/history", json!({})).unwrap()["batches"][0],
        status["batch"]
    );
    db.execute_batch("UPDATE import_rows SET doc=json_set(doc,'$.resolvedReferences',json_object(json_array('unknown'),'secret'))").unwrap();
    hidden(&mut db);
}

#[edaya_foundation::scenario]
fn import_requests_keep_internal_messages_and_invalid_fields_out() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    for path in [
        "imports/internal-import-authorization",
        "imports/internal-import-parsed",
        "imports/status/details",
    ] {
        assert_eq!(post(&mut db, path, id.clone()), Err(Error::Missing));
    }
    assert_eq!(
        request(&mut db, "GET", "imports/detail", id.clone()),
        Err(Error::Missing)
    );
    assert!(matches!(
        post(
            &mut db,
            "imports/status",
            json!({"batchId":id["batchId"],"extra":1})
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        post(&mut db, "imports/history", json!({"limit":101})),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        post(&mut db, "imports/export", json!({"limit":501})),
        Err(Error::Invalid(_))
    ));
    let mut bad =
        json!({"batchId":id["batchId"],"type":"students","fileName":"names.csv","base64":"***"});
    assert!(matches!(
        edaya_http::imports::decode_upload(&mut bad),
        Err(Error::Conflict("IMPORT_BASE64_INVALID", _))
    ));
}
