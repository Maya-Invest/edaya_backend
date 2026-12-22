use super::*;

#[edaya_foundation::scenario]
fn capacity_lost_after_approval_blocks_the_cohort_and_its_dependents() {
    let mut db = curriculum_school();
    db.execute_batch("UPDATE classes SET doc=json_set(doc,'$.capacity',3) WHERE id='a'")
        .unwrap();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name", "class_id"],
        json!([
            ["IMP-A", "Aya", "A", "a"],
            ["IMP-B", "Ali", "B", "a"],
            ["IMP-C", "Jim", "C", ""]
        ]),
    );
    upload(
        &mut db,
        &id,
        "guardians",
        &[
            "identifier",
            "first_name",
            "last_name",
            "student_identifiers",
        ],
        json!([["IMP-G", "Ada", "A", "IMP-A"]]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"pending":4}), "{d}");
    confirm(&mut db, &d).unwrap();
    db.execute_batch("UPDATE classes SET doc=json_set(doc,'$.capacity',2) WHERE id='a'")
        .unwrap();
    for _ in 0..6 {
        if !step(&mut db).unwrap() {
            break;
        }
    }
    let result = post(&mut db, "imports/detail", id).unwrap();
    assert_eq!(result["batch"]["state"], "completed");
    assert_eq!(
        result["counts"],
        json!({"blocked":2,"dependency_blocked":1,"created":1,"studentsRegistered":1})
    );
    for row in result["rows"].as_array().unwrap() {
        match row["values"]["identifier"].as_str().unwrap() {
            "IMP-A" | "IMP-B" => {
                assert_eq!(row["issues"][0]["code"], "IMPORT_CLASS_CAPACITY_CONFLICT")
            }
            "IMP-C" => assert_eq!(row["outcome"], "created"),
            "IMP-G" => assert_eq!(row["issues"][0]["code"], "IMPORT_DEPENDENCY_BLOCKED"),
            _ => panic!("unexpected identifier"),
        }
    }
}

#[edaya_foundation::scenario]
fn concurrent_identifier_claim_blocks_execution_instead_of_updating_a_new_target() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name"],
        json!([["new-01", "Aya", "A"]]),
    );
    let d = preview(&mut db, &id);
    confirm(&mut db, &d).unwrap();
    db.execute_batch("UPDATE students SET doc=json_set(doc,'$.identifier','NEW-01') WHERE id='s1'")
        .unwrap();
    assert!(matches!(
        step(&mut db),
        Err(Error::Conflict("IMPORT_TARGET_CHANGED", _))
    ));
    assert!(step(&mut db).unwrap());
    let result = post(&mut db, "imports/detail", id).unwrap();
    assert_eq!(result["counts"], json!({"blocked":1}));
    assert_eq!(
        result["rows"][0]["issues"][0]["code"],
        "IMPORT_TARGET_CHANGED"
    );
}

#[edaya_foundation::scenario]
fn correction_report_preserves_source_order_and_sparse_columns() {
    let mut db = curriculum_school();
    copy_class(&db, "other-class", "Class A");
    let id = create(&mut db);
    let file = upload(
        &mut db,
        &id,
        "students",
        &["last_name", "first_name", "class_name"],
        json!([
            ["A", "Aya", "Class A"],
            ["B", "Jim", "Unknown"],
            ["C", "Idris", ""]
        ]),
    );
    let detail = preview(&mut db, &id);
    assert_eq!(
        detail["counts"],
        json!({"blocked":2,"pending":1}),
        "{detail}"
    );
    let report = post(
        &mut db,
        "imports/report",
        json!({"batchId":id["batchId"],"fileId":file["fileId"],"format":"csv"}),
    )
    .unwrap();
    assert_eq!(
        report["headers"],
        json!([
            "row_id",
            "target_id",
            "source_id",
            "on_existing",
            "_outcome",
            "_issues",
            "_source_file",
            "_source_row",
            "class_name",
            "first_name",
            "last_name"
        ])
    );
    let lines = report["rows"].as_array().unwrap();
    for (i, row) in lines.iter().enumerate() {
        assert_eq!(row[7], i + 2);
        assert!(
            detail["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["id"] == row[0] && r["source"]["row"] == row[7])
        );
    }
    for (i, code) in ["IMPORT_REFERENCE_AMBIGUOUS", "IMPORT_REFERENCE_UNRESOLVED"]
        .iter()
        .enumerate()
    {
        let issue = lines[i][5].as_str().unwrap();
        assert!(
            issue.contains(code) && issue.contains("class_name") && !issue.contains("classGroups"),
            "{issue}"
        );
    }
    assert_eq!(lines[1][8], "Unknown");
}
