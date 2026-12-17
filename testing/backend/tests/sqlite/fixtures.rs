use super::*;

#[cfg(feature = "local-fixtures")]
#[test]
fn standalone_client_history_initializes_both_schools() {
    let mut fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/demo.json")).unwrap();
    let schools: Vec<InitialSchool> = serde_json::from_value(fixture["schools"].take()).unwrap();
    assert_eq!(schools.len(), 2);
    for (i, seed) in schools.iter().enumerate() {
        let db = Database::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        seed.initialize(&FixtureSql(&db)).unwrap();
        for (table, expected) in [
            ("enrollments", 30),
            ("subject_enrollments", 210),
            ("grade_scores", 162),
            ("report_cards", 30),
            ("class_subject_progress", 3),
            ("attachments", 30),
        ] {
            let n: i64 = db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, if i == 0 { expected } else { 0 }, "{table}");
        }
    }
}

#[cfg(feature = "staging-seed")]
#[test]
fn staging_demo_reset_is_scoped_to_marked_schools() {
    use edaya_sqlite::Sql;
    use edaya_sqlite::demo::{Action, IDS, MARKERS, Plan};
    let mut data: Value =
        serde_json::from_str(include_str!("../../fixtures/staging.json")).unwrap();
    let schools: [InitialSchool; 2] = serde_json::from_value(data["schools"].take()).unwrap();
    let tenants = serde_json::from_value(data["tenants"].take()).unwrap();
    let subjects = ["staff".into(), "teacher".into(), "guardian".into()];
    let mut plan = Plan {
        action: Action::Seed,
        cohort: "original".into(),
        recipe: "v1".into(),
    };
    let platform = Database::open_in_memory().unwrap();
    platform
        .execute_batch(edaya_sqlite::platform::SCHEMA)
        .unwrap();
    platform.execute_batch(MARKERS).unwrap();
    let directory = FixtureSql(&platform);
    directory
        .execute(
            "INSERT INTO membership_index(subject, school) VALUES('other','other')",
            &[],
        )
        .unwrap();
    directory
        .execute("INSERT INTO system_settings(slot,doc) VALUES(1,'{}')", &[])
        .unwrap();
    plan.platform(&directory, &tenants, &subjects, false)
        .unwrap();
    let school = Database::open_in_memory().unwrap();
    school.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    school.execute_batch(SCHEMA).unwrap();
    school.execute_batch(MARKERS).unwrap();
    let db = FixtureSql(&school);
    let stats = plan.school(&db, &schools[0], false).unwrap();
    assert_eq!(stats["students"], 30);
    db.execute(
        "UPDATE students SET doc=json_set(doc,'$.firstName','Edited')",
        &[],
    )
    .unwrap();
    plan.school(&db, &schools[0], false).unwrap();
    let edited = "SELECT id AS doc FROM students WHERE doc->>'$.firstName'='Edited'";
    assert_eq!(db.documents(edited, &[]).unwrap().len(), 30);
    plan.action = Action::Reset;
    plan.platform(&directory, &tenants, &subjects, false)
        .unwrap();
    assert_eq!(
        directory
            .documents(
                "SELECT subject AS doc FROM membership_index WHERE school='other'",
                &[]
            )
            .unwrap(),
        ["other"]
    );
    assert_eq!(
        directory
            .documents("SELECT doc FROM system_settings", &[])
            .unwrap(),
        ["{}"]
    );
    assert_eq!(plan.school(&db, &schools[0], false).unwrap(), stats);
    assert!(db.documents(edited, &[]).unwrap().is_empty());
    // Neither an unrelated school nor a colliding ID without the marker may be touched.
    assert_eq!(plan.school(&db, &schools[1], false), Err(Error::Forbidden));
    db.execute("DELETE FROM demo_seeds", &[]).unwrap();
    directory
        .execute("DELETE FROM demo_seeds WHERE school=?", &[IDS[0]])
        .unwrap();
    for action in [Action::Seed, Action::Verify, Action::Reset] {
        plan.action = action;
        assert!(matches!(
            plan.school(&db, &schools[0], false),
            Err(Error::Conflict("demo_unmanaged_school", _))
        ));
        assert!(matches!(
            plan.platform(&directory, &tenants, &subjects, false),
            Err(Error::Conflict("demo_unmanaged_school", _))
        ));
    }
    assert_eq!(
        db.documents("SELECT id AS doc FROM students", &[])
            .unwrap()
            .len(),
        30
    );
}
