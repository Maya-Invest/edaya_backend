use super::{changes::apply_batch, *};

#[edaya_foundation::scenario]
fn a_matching_discipline_requires_an_explicit_revision_bound_decision() {
    let mut db = curriculum_school();
    post(
        &mut db,
        "commands/configure-academic-discipline",
        json!({"id":"dance","name":"Dance"}),
    )
    .unwrap();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "academic_disciplines",
        &["name", "short_name", "on_existing"],
        json!([["Dance", "DNC", "M"]]),
    );
    let draft = preview(&mut db, &id);
    let row = &draft["rows"][0];
    assert_eq!(
        row["issues"][0]["code"], "IMPORT_TARGET_DECISION_REQUIRED",
        "{row}"
    );
    let mut query = json!({"batchId":id["batchId"],"rowId":row["id"],"field":"target"});
    let choices = post(&mut db, "imports/candidates", query.clone()).unwrap();
    assert_eq!(choices["candidates"][0]["id"], "dance");
    query["revision"] = choices["revision"].clone();
    query["decision"] = json!("update");
    query["targetId"] = json!("missing");
    assert!(matches!(
        post(&mut db, "imports/resolve", query.clone()),
        Err(Error::Conflict("IMPORT_TARGET_RESTRICTED_OR_MISSING", _))
    ));
    query["targetId"] = json!("dance");
    post(&mut db, "imports/resolve", query.clone()).unwrap();
    assert!(matches!(
        post(&mut db, "imports/resolve", query),
        Err(Error::Conflict("IMPORT_PREVIEW_STALE", _))
    ));
    assert_eq!(apply_batch(&mut db, &id, 1)["updated"], 1);
    let labels:String=db.query_row("SELECT json_group_object(id,doc->>'$.shortName') FROM academic_disciplines WHERE doc->>'$.name'='Dance'",[],|r| r.get(0)).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&labels).unwrap(),
        json!({"dance":"DNC"})
    );
}

#[edaya_foundation::scenario]
fn several_rows_are_settled_together_or_not_at_all() {
    let mut db = curriculum_school();
    for (id, name) in [("dance", "Dance"), ("song", "Song")] {
        post(
            &mut db,
            "commands/configure-academic-discipline",
            json!({"id":id,"name":name}),
        )
        .unwrap();
    }
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "academic_disciplines",
        &["name", "short_name", "on_existing"],
        json!([["Dance", "DNC", "M"], ["Song", "SNG", "M"]]),
    );
    let draft = preview(&mut db, &id);
    // Each row already names the only record it can be about.
    let rows: Vec<Value> = draft["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let found = &row["issues"][0]["candidates"];
            assert_eq!(found.as_array().unwrap().len(), 1, "{row}");
            json!({"rowId":row["id"],"field":"target","decision":"update","targetId":found[0]})
        })
        .collect();
    let query = |rows: &[Value]| json!({"batchId":id["batchId"],"revision":draft["batch"]["revision"],"rows":rows});
    let mut wrong = rows.clone();
    wrong[1]["targetId"] = json!("missing");
    assert!(matches!(
        post(&mut db, "imports/resolve", query(&wrong)),
        Err(Error::Conflict("IMPORT_TARGET_RESTRICTED_OR_MISSING", _))
    ));
    let untouched = post(&mut db, "imports/detail", id.clone()).unwrap();
    assert_eq!(untouched["rows"], draft["rows"]);
    assert_eq!(untouched["batch"]["revision"], draft["batch"]["revision"]);
    assert!(matches!(
        post(&mut db, "imports/resolve", query(&[])),
        Err(Error::Invalid("Invalid rows"))
    ));
    let mut mixed = query(&rows);
    mixed["rowId"] = rows[0]["rowId"].clone();
    assert!(matches!(
        post(&mut db, "imports/resolve", mixed),
        Err(Error::Invalid(_))
    ));

    // A newer client cannot silently apply only the understood part of a batch.
    let mut unsupported = query(&rows);
    unsupported["rows"][1]["overwrite"] = json!(true);
    assert!(matches!(
        post(&mut db, "imports/resolve", unsupported),
        Err(Error::Invalid(_))
    ));
    let after_rejections = post(&mut db, "imports/detail", id.clone()).unwrap();
    assert_eq!(after_rejections["rows"], draft["rows"]);
    assert_eq!(
        after_rejections["batch"]["revision"],
        draft["batch"]["revision"]
    );

    let settled = post(&mut db, "imports/resolve", query(&rows)).unwrap();
    assert_eq!(settled["counts"], json!({"pending":2}), "{settled}");
    assert!(matches!(
        post(&mut db, "imports/resolve", query(&rows)),
        Err(Error::Conflict("IMPORT_PREVIEW_STALE", _))
    ));
    assert_eq!(apply_batch(&mut db, &id, 2)["updated"], 2);
}

fn links(db: &Database) -> Vec<String> {
    let values: String = db.query_row("SELECT json_group_array(student) FROM (SELECT student FROM guardian_links WHERE guardian='guardian-id' ORDER BY student)", [], |r| r.get(0)).unwrap();
    serde_json::from_str(&values).unwrap()
}
fn replace_links(db: &mut Database, rows: Value) -> Value {
    let batch = create(db);
    upload(
        db,
        &batch,
        "guardian_relationships",
        &[
            "guardian_id",
            "student_id",
            "relationship",
            "complete_collection",
            "on_existing",
        ],
        rows,
    );
    batch
}
#[edaya_foundation::scenario]
fn incomplete_guardian_replacement_preserves_the_entire_collection() {
    let mut db = curriculum_school();
    let id = replace_links(
        &mut db,
        json!([
            ["guardian-id", "s1", "parent", true, "O"],
            ["guardian-id", "s2", "parent", false, "M"]
        ]),
    );
    let review = preview(&mut db, &id);
    assert!(
        review["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["issues"][0]["code"] == "IMPORT_COMPLETE_COLLECTION_REVIEW_REQUIRED"),
        "{}",
        review["rows"]
    );
    assert!(matches!(
        confirm(&mut db, &review),
        Err(Error::Conflict("IMPORT_NO_READY_ROWS", _))
    ));
    assert_eq!(links(&db), ["s1", "s2"]);
    let replacement = replace_links(&mut db, json!([["guardian-id", "s1", "parent", true, "O"]]));
    apply_batch(&mut db, &replacement, 1);
    assert_eq!(links(&db), ["s1"]);
}

#[edaya_foundation::scenario]
fn changing_an_omitted_link_after_approval_blocks_the_deletion() {
    let mut db = curriculum_school();
    let id = replace_links(&mut db, json!([["guardian-id", "s1", "parent", true, "O"]]));
    let draft = preview(&mut db, &id);
    confirm(&mut db, &draft).unwrap();
    db.execute_batch("UPDATE guardian_links SET doc=json_set(doc,'$.notes','new restriction') WHERE student='s2'").unwrap();
    assert!(matches!(
        step(&mut db),
        Err(Error::Conflict("IMPORT_TARGET_CHANGED", _))
    ));
    assert_eq!(links(&db), ["s1", "s2"]);
    let detail = post(&mut db, "imports/detail", id).unwrap();
    assert_eq!(detail["counts"]["blocked"], 1);
}

#[edaya_foundation::scenario]
fn reviewed_imports_cannot_rewrite_accepted_fees_or_posted_cash() {
    let mut db = fee_school(false);
    let first = create(&mut db);
    let headers = [
        "student_id",
        "catalog_service_id",
        "reference",
        "amount",
        "method",
        "payment_date",
        "on_existing",
    ];
    upload(
        &mut db,
        &first,
        "payments",
        &headers,
        json!([["s1", "fee", "REC", 200, "cash", "2026-09-23", "M"]]),
    );
    apply_batch(&mut db, &first, 1);
    let revise = create(&mut db);
    upload(
        &mut db,
        &revise,
        "billing",
        &["student_id", "catalog_service_id", "amount", "on_existing"],
        json!([["s1", "fee", 120, "M"]]),
    );
    upload(
        &mut db,
        &revise,
        "payments",
        &headers,
        json!([["s1", "fee", "REC", 120, "cash", "2026-09-23", "M"]]),
    );
    let d = preview(&mut db, &revise);
    assert_eq!(d["counts"], json!({"blocked":2}), "{}", d["rows"]);
    let mut issues: Vec<_> = d["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["issues"][0]["code"].as_str().unwrap())
        .collect();
    issues.sort();
    assert_eq!(
        issues,
        [
            "IMPORT_FINANCIAL_ADJUSTMENT_REQUIRED",
            "IMPORT_FINANCIAL_REVERSAL_REQUIRED"
        ]
    );
    assert!(matches!(
        confirm(&mut db, &d),
        Err(Error::Conflict("IMPORT_NO_READY_ROWS", _))
    ));
}

#[edaya_foundation::scenario]
fn obsolete_columns_offer_safe_migrations_without_silently_rebinding_people() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "teachers",
        &["code", "discipline_codes", "first_name", "last_name"],
        json!([["T-1", "SCI", "John", "Smith"]]),
    );
    upload(
        &mut db,
        &id,
        "guardians",
        &["identifier", "students"],
        json!([["P-1", "S-1"]]),
    );
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "national_matricule", "class_code"],
        json!([["S-1", "001", "A"]]),
    );
    let draft = preview(&mut db, &id);
    let mut suggested = json!({});
    for row in draft["rows"].as_array().unwrap() {
        for issue in row["issues"].as_array().unwrap() {
            if issue["code"] == "IMPORT_COLUMN_UNSUPPORTED" {
                suggested[issue["column"].as_str().unwrap()] = issue["replacementColumns"].clone();
            }
        }
    }
    assert_eq!(suggested["code"], json!(["identifier"]), "{suggested}");
    assert_eq!(
        suggested["discipline_codes"],
        json!([
            "discipline_ids",
            "discipline_names",
            "discipline_short_names"
        ])
    );
    assert_eq!(
        suggested["students"],
        json!(["student_ids", "student_identifiers"])
    );
    assert_eq!(
        suggested["national_matricule"],
        json!(["global_identifier"])
    );
    assert!(
        suggested["class_code"]
            .as_array()
            .unwrap()
            .contains(&json!("class_id"))
    );
    assert!(matches!(
        confirm(&mut db, &draft),
        Err(Error::Conflict("IMPORT_NO_READY_ROWS", _))
    ));
}

#[edaya_foundation::scenario]
fn validation_points_to_the_supplied_header_not_the_internal_reference_key() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &[
            "first_name",
            "last_name",
            "class_name",
            "Date naissance",
            "is_repeating",
        ],
        json!([
            ["Aya", "One", "Classe inconnue", "", ""],
            ["Ami", "Two", "", "2012-02-30", ""],
            ["Ian", "Three", "", "", "sometimes"],
            ["", "Four", "", "", ""],
            ["Sia", "", "", "", ""]
        ]),
    );
    upload(
        &mut db,
        &id,
        "guardians",
        &["last_name", "student_ids"],
        json!([["Kone", "s1;unknown"]]),
    );
    upload(
        &mut db,
        &id,
        "classes",
        &["name", "grade_id", "Capacité"],
        json!([["New", "g0", "twenty"]]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"blocked":7}));
    let mut by_column = json!({});
    for row in d["rows"].as_array().unwrap() {
        let issue = &row["issues"][0];
        by_column[issue["column"].as_str().unwrap()] = issue["code"].clone();
    }
    assert_eq!(
        by_column,
        json!({
            "first_name":"IMPORT_VALUE_INVALID",
            "last_name":"IMPORT_VALUE_INVALID",
            "class_name":"IMPORT_REFERENCE_UNRESOLVED",
            "Date naissance":"IMPORT_DATE_INVALID",
            "is_repeating":"IMPORT_BOOLEAN_INVALID",
            "student_ids":"IMPORT_REFERENCE_UNRESOLVED",
            "Capacité":"IMPORT_NUMBER_INVALID"
        })
    );
}

#[edaya_foundation::scenario]
fn conflicting_references_name_the_column_and_ambiguous_ones_keep_the_resolution_key() {
    let mut db = curriculum_school();
    db.execute_batch(
        "INSERT INTO classes(label_key,id_key,doc)
        SELECT 'second','second',json_set(doc,'$.id','second','$.capacity',10,'$.shortName','West')
        FROM classes WHERE id='a';
        UPDATE classes SET doc=json_set(doc,'$.shortName','East') WHERE id='a'",
    )
    .unwrap();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &[
            "first_name",
            "last_name",
            "class_id",
            "class_name",
            "class_short_name",
        ],
        json!([
            ["A", "One", "a", "", "West"],
            ["B", "Two", "", "Class A", ""]
        ]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"blocked":2}), "{d}");
    let row = |n| {
        d["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["source"]["row"] == n)
            .unwrap()
    };
    assert_eq!(row(2)["issues"][0]["code"], "IMPORT_REFERENCE_CONFLICTING");
    assert_eq!(row(2)["issues"][0]["column"], "class_short_name");
    let key = r#"["classGroups",[{"field":"name","value":"Class A"}],{}]"#;
    assert_eq!(row(3)["issues"][0]["code"], "IMPORT_REFERENCE_AMBIGUOUS");
    assert_eq!(row(3)["issues"][0]["column"], key);
    let mut query = json!({"batchId":id["batchId"],"rowId":row(3)["id"],"field":key});
    let choices = post(&mut db, "imports/candidates", query.clone()).unwrap();
    assert_eq!(choices["candidates"].as_array().unwrap().len(), 2);
    query["revision"] = choices["revision"].clone();
    query["targetId"] = json!("second");
    let resolved = post(&mut db, "imports/resolve", query).unwrap();
    assert_eq!(
        resolved["counts"],
        json!({"pending":1,"blocked":1}),
        "{resolved}"
    );
    assert_eq!(apply_batch(&mut db, &id, 1)["studentsEnrolled"], 1);
}

#[edaya_foundation::scenario]
fn distinct_people_may_omit_ids_but_shared_sources_and_equivalent_identifiers_conflict() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &[
            "source_id",
            "target_id",
            "first_name",
            "last_name",
            "identifier",
        ],
        json!([
            ["", "", "Aya", "Kone", ""],
            ["", "", "Aya", "Kone", null],
            ["", "", "Ron", "A", "Ａ１"],
            ["", "", "Ian", "B", "a1"],
            ["repeat", "s1", "One", "Test", ""],
            ["repeat", "s2", "Two", "Test", ""]
        ]),
    );
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"pending":2,"blocked":4}), "{d}");
    for r in d["rows"].as_array().unwrap() {
        let n = r["source"]["row"].as_u64().unwrap();
        if n < 4 {
            assert_eq!(r["outcome"], "pending");
        } else {
            assert_eq!(r["issues"][0]["code"], "IMPORT_DUPLICATE_TARGET");
            assert_eq!(
                r["issues"][0]["column"],
                if n < 6 { "identifier" } else { "source_id" }
            );
        }
    }
    assert_eq!(apply_batch(&mut db, &id, 2)["created"], 2);
}
