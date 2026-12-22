use super::*;

pub(super) fn apply_batch(db: &mut Database, id: &Value, n: usize) -> Value {
    let draft = preview(db, id);
    assert_eq!(draft["counts"]["pending"], n, "{}", draft["rows"]);
    confirm(db, &draft).unwrap();
    for _ in 0..n + 2 {
        if !step(db).unwrap() {
            break;
        }
    }
    let done = post(db, "imports/detail", id.clone()).unwrap();
    assert_eq!(done["batch"]["state"], "completed", "{}", done["rows"]);
    done["counts"].clone()
}

fn person(db: &Database, table: &str, code: &str) -> Value {
    let sql = format!("SELECT doc FROM {table} WHERE doc->>'$.identifier'=?1");
    let row: String = db.query_row(&sql, [code], |r| r.get(0)).unwrap();
    serde_json::from_str(&row).unwrap()
}

#[edaya_foundation::scenario]
fn annual_assignment_and_staff_corrections_reuse_the_imported_people() {
    let mut db = curriculum_school();
    let batch = create(&mut db);
    upload(
        &mut db,
        &batch,
        "academic_disciplines",
        &["name"],
        json!([["Music"]]),
    );
    upload(
        &mut db,
        &batch,
        "teachers",
        &[
            "identifier",
            "first_name",
            "last_name",
            "discipline_names",
            "declared_hours",
        ],
        json!([["NEW-T", "Bea", "Hall", "Music", 12]]),
    );
    upload(
        &mut db,
        &batch,
        "staff",
        &[
            "identifier",
            "first_name",
            "last_name",
            "profile_role",
            "phone",
        ],
        json!([["NEW-S", "Bob", "Ray", "secrétaire", "#12345678900"]]),
    );
    upload(
        &mut db,
        &batch,
        "teacher_assignments",
        &[
            "teacher_identifier",
            "class_id",
            "subject_id",
            "kind",
            "responsibility",
        ],
        json!([["NEW-T", "a", "literature", "subject", "support"]]),
    );
    let created = apply_batch(&mut db, &batch, 4);
    assert_eq!(created["annualProfilesSaved"], 1);
    let staff = person(&db, "staff_members", "NEW-S");
    assert_eq!(staff["profileRole"], "secretary");
    assert_eq!(staff["phone"], "+12345678900");
    let teacher = person(&db, "teachers", "NEW-T");
    let corrected = create(&mut db);
    for (kind, code) in [("staff", "NEW-S"), ("teachers", "NEW-T")] {
        upload(
            &mut db,
            &corrected,
            kind,
            &["identifier", "last_name", "is_active", "on_existing"],
            json!([[code, "Dunn", "non", "M"]]),
        );
    }
    assert_eq!(apply_batch(&mut db, &corrected, 2)["updated"], 2);
    for (table, code, original) in [
        ("staff_members", "NEW-S", staff),
        ("teachers", "NEW-T", teacher),
    ] {
        let updated = person(&db, table, code);
        assert_eq!(updated["id"], original["id"]);
        assert_eq!(updated["firstName"], original["firstName"]);
        assert_eq!(updated["lastName"], "Dunn");
        assert_eq!(updated["isActive"], false);
    }
}

#[edaya_foundation::scenario]
fn family_merge_retains_links_and_skip_does_not_overwrite_existing_contacts() {
    let mut db = curriculum_school();
    let first = create(&mut db);
    upload(
        &mut db,
        &first,
        "classes",
        &["name", "grade_id", "capacity", "attendance_mode"],
        json!([["West", "g0", 4, "daily"]]),
    );
    upload(
        &mut db,
        &first,
        "students",
        &["identifier", "first_name", "last_name", "class_name"],
        json!([["KID", "Kim", "Ray", "West"]]),
    );
    upload(
        &mut db,
        &first,
        "guardians",
        &[
            "identifier",
            "first_name",
            "last_name",
            "student_identifiers",
            "is_primary",
        ],
        json!([["DAD", "Phil", "Ray", "KID", "oui"]]),
    );
    assert_eq!(apply_batch(&mut db, &first, 3)["guardianLinksCreated"], 1);
    let guardian = person(&db, "guardians", "DAD");
    let second = create(&mut db);
    upload(
        &mut db,
        &second,
        "guardians",
        &[
            "identifier",
            "last_name",
            "student_identifiers",
            "is_primary",
            "on_existing",
        ],
        json!([["DAD", "Sim", "KID", "non", "M"]]),
    );
    upload(
        &mut db,
        &second,
        "students",
        &["identifier", "first_name", "on_existing"],
        json!([["KID", "Changed", "S"]]),
    );
    let result = apply_batch(&mut db, &second, 2);
    assert_eq!(result["skipped"], 1);
    assert_eq!(result["updated"], 1);
    assert_eq!(person(&db, "students", "KID")["firstName"], "Kim");
    assert_eq!(person(&db, "guardians", "DAD")["lastName"], "Sim");
    assert_eq!(person(&db, "guardians", "DAD")["id"], guardian["id"]);
    assert!(result["guardianLinksCreated"].is_null());
}

#[edaya_foundation::scenario]
fn invalid_cohort_rows_are_isolated_from_the_eligible_student() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &[
            "identifier",
            "first_name",
            "last_name",
            "birth_date",
            "on_existing",
        ],
        json!([
            ["A1", "One", "One", "2024-02-30", "M"],
            ["B2", "Two", "Two", "2030-01-01", "M"],
            ["C3", "Three", "Three", "12/01/2016", "M"],
            ["D4", "Four", "Four", "2017-01-11", "bad"],
            ["DUP", "Dup", "One", "", "M"],
            ["dup", "Dup", "Two", "", "M"],
            ["VALID", "Ana", "Kay", "2016-04-01", "M"]
        ]),
    );
    let draft = preview(&mut db, &id);
    assert_eq!(
        draft["counts"],
        json!({"blocked":6,"pending":1}),
        "{}",
        draft["rows"]
    );
    let mut issues: Vec<_> = draft["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["issues"][0]["code"].as_str())
        .collect();
    issues.sort();
    assert_eq!(
        issues,
        [
            "IMPORT_BIRTH_DATE_FUTURE",
            "IMPORT_DATE_FORMAT",
            "IMPORT_DATE_INVALID",
            "IMPORT_DUPLICATE_TARGET",
            "IMPORT_DUPLICATE_TARGET",
            "IMPORT_ON_EXISTING_INVALID"
        ]
    );
    confirm(&mut db, &draft).unwrap();
    assert!(step(&mut db).unwrap());
    assert_eq!(person(&db, "students", "VALID")["firstName"], "Ana");
    assert_eq!(db.query_row("SELECT count(*) FROM students WHERE doc->>'$.identifier' IN ('A1','B2','C3','D4','DUP','dup')",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}

#[edaya_foundation::scenario]
fn same_rank_import_kinds_do_not_split_duplicate_name_checks() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "academic_disciplines",
        &["name", "short_name"],
        json!([
            ["Arts", "Art"],
            [" ARTS ", "Painting"],
            ["Music", ""],
            ["History", null]
        ]),
    );
    upload(
        &mut db,
        &id,
        "placement_statuses",
        &["name", "short_name"],
        json!([["Arts", "Art"]]),
    );
    // Exercise an exact ordering instead of relying on random server IDs.
    db.execute_batch(
        "UPDATE import_rows SET id=CASE doc->>'$.type'
        WHEN 'placement_statuses' THEN '2a' ELSE CAST(doc->>'$.source.row' AS TEXT) END;
        UPDATE import_rows SET doc=json_set(doc,'$.id',id,'$.values.row_id',id);",
    )
    .unwrap();
    let d = preview(&mut db, &id);
    assert_eq!(d["counts"], json!({"blocked":2,"pending":3}), "{d}");
    for row in d["rows"].as_array().unwrap() {
        if matches!(row["id"].as_str(), Some("2" | "3")) {
            assert_eq!(row["issues"][0]["code"], "IMPORT_TARGET_DECISION_REQUIRED");
        } else {
            assert_eq!(row["outcome"], "pending");
        }
    }
}

#[edaya_foundation::scenario]
fn normalized_identifier_looks_up_the_same_student_and_blank_overwrite_preserves_it() {
    let mut db = curriculum_school();
    let id = create(&mut db);
    upload(
        &mut db,
        &id,
        "students",
        &["identifier", "first_name", "last_name"],
        json!([["A1", "Aya", "Test"]]),
    );
    assert_eq!(apply_batch(&mut db, &id, 1)["created"], 1);
    let target = person(&db, "students", "A1")["id"].clone();
    let edit = create(&mut db);
    upload(
        &mut db,
        &edit,
        "students",
        &["identifier", "last_name"],
        json!([["ａ１", "Kone"]]),
    );
    assert_eq!(apply_batch(&mut db, &edit, 1)["updated"], 1);
    let overwrite = create(&mut db);
    upload(
        &mut db,
        &overwrite,
        "students",
        &["target_id", "identifier", "last_name", "on_existing"],
        json!([[target, "", "Kouame", "O"]]),
    );
    assert_eq!(apply_batch(&mut db, &overwrite, 1)["updated"], 1);
    let saved = person(&db, "students", "A1");
    assert_eq!(saved["id"], target);
    assert_eq!(saved["lastName"], "Kouame");
}
