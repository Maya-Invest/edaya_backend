use super::*;

fn denied(db: &mut Database, path: &str, input: Value, code: &str) {
    let result = post(db, path, input);
    assert!(
        matches!(&result,Err(Error::Conflict(c,_)) if *c==code),
        "{path}: expected {code}, got {result:?}"
    );
}

#[edaya_foundation::scenario]
fn publishing_is_exclusive_and_archival_is_final_for_both_commands_and_entity_saves() {
    let mut db = curriculum_school();
    let current = json!({"academicYearId":"y1"});
    let next = json!({"academicYearId":"y2"});
    let publish = "commands/publish-academic-year";
    let archive = "commands/archive-academic-year";
    let save = "entities/academic-years/save";
    denied(
        &mut db,
        publish,
        next.clone(),
        "ACADEMIC_YEAR_ALREADY_PUBLISHED",
    );
    denied(
        &mut db,
        archive,
        next.clone(),
        "ACADEMIC_YEAR_NOT_PUBLISHED",
    );
    denied(&mut db, publish, current.clone(), "ACADEMIC_YEAR_NOT_DRAFT");
    let mut year = request(&mut db, "GET", "entities/academic-years/y2", json!({})).unwrap();
    year["status"] = json!("published");
    denied(
        &mut db,
        save,
        year.clone(),
        "ACADEMIC_YEAR_ALREADY_PUBLISHED",
    );
    year["status"] = json!("archived");
    denied(
        &mut db,
        save,
        year.clone(),
        "ACADEMIC_YEAR_INVALID_STATUS_TRANSITION",
    );
    year["id"] = json!("bypass");
    denied(&mut db, save, year, "ACADEMIC_YEAR_INVALID_STATUS");
    denied(
        &mut db,
        "entities/academic-years/delete",
        json!({"id":"y2"}),
        "ACADEMIC_YEAR_HAS_DEPENDENCIES",
    );
    let mut closed = post(&mut db, archive, current).unwrap();
    assert_eq!(closed["status"], "archived");
    closed["name"] = json!("Changed");
    denied(&mut db, save, closed, "ACADEMIC_YEAR_ARCHIVED");
    assert_eq!(post(&mut db, publish, next).unwrap()["status"], "published");
}

#[edaya_foundation::scenario]
fn calendar_edits_reconcile_selected_periods_and_rollback_when_a_window_cannot_be_saved() {
    let mut db = curriculum_school();
    choose_subject(&db, "literature-a", "e1");
    let participation = |db: &Database| -> Value {
        let doc: String = db
            .query_row(
                "SELECT doc FROM subject_enrollments WHERE placement='e1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&doc).unwrap()
    };
    let original = participation(&db);
    let mut period = request(&mut db, "GET", "entities/academic-periods/p1", json!({})).unwrap();
    period["endDate"] = json!("2026-12-18T00:00:00Z");
    let save = "entities/academic-periods/save";
    db.execute_batch("CREATE TRIGGER reject_window BEFORE UPDATE ON subject_enrollments BEGIN SELECT RAISE(ABORT,'storage'); END;").unwrap();
    assert_eq!(post(&mut db, save, period.clone()), Err(Error::Storage));
    assert_eq!(participation(&db), original);
    assert!(
        request(&mut db, "GET", "entities/academic-periods/p1", json!({})).unwrap()["endDate"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-31")
    );
    db.execute_batch("DROP TRIGGER reject_window").unwrap();
    post(&mut db, save, period).unwrap();
    let adjusted = participation(&db);
    assert_eq!(
        adjusted["revision"],
        original["revision"].as_u64().unwrap_or_default() + 1
    );
    assert!(
        adjusted["periods"][0]["endsAt"]
            .as_str()
            .unwrap()
            .starts_with("2026-12-19")
    );
    let mut year = request(&mut db, "GET", "entities/academic-years/y1", json!({})).unwrap();
    year["endDate"] = json!("2026-12-01T00:00:00Z");
    denied(
        &mut db,
        "entities/academic-years/save",
        year.clone(),
        "ACADEMIC_YEAR_EXCLUDES_PERIODS",
    );
    year["endDate"] = json!("2027-06-30T00:00:00Z");
    post(&mut db, "entities/academic-years/save", year).unwrap();
    let updated = participation(&db);
    assert_eq!(
        updated["revision"],
        adjusted["revision"].as_u64().unwrap() + 1
    );
    assert!(
        updated["endedAt"]
            .as_str()
            .unwrap()
            .starts_with("2027-07-01")
    );
}

#[edaya_foundation::scenario]
fn academic_periods_are_inclusive_and_cannot_be_reparented_or_deleted_after_publication() {
    let mut db = curriculum_school();
    let path = "commands/create-academic-period";
    let mut term = json!({"id":"p2","schoolId":"eden","academicYearId":"y1","type":"trimester","name":"Term 2","isPublished":false,"startDate":"2026-12-31","endDate":"2027-04-01"});
    denied(&mut db, path, term.clone(), "ACADEMIC_PERIOD_OVERLAP");
    term["startDate"] = json!("2027-01-01");
    term["endDate"] = json!("2027-09-01");
    denied(&mut db, path, term.clone(), "ACADEMIC_PERIOD_OUTSIDE_YEAR");
    term["endDate"] = json!("2027-04-01");
    post(&mut db, path, term.clone()).unwrap();
    term["academicYearId"] = json!("y2");
    denied(&mut db, path, term, "ACADEMIC_PERIOD_PARENT_IMMUTABLE");
    let published = post(
        &mut db,
        "commands/publish-academic-period",
        json!({"academicPeriodId":"p2"}),
    )
    .unwrap();
    assert_eq!(published["isPublished"], true);
    denied(
        &mut db,
        "entities/academic-periods/delete",
        json!({"id":"p2"}),
        "ACADEMIC_PERIOD_NOT_DRAFT",
    );
}

#[edaya_foundation::scenario]
fn existing_enrollments_and_offerings_prevent_destructive_catalog_changes() {
    let mut db = curriculum_school();
    denied(
        &mut db,
        "entities/subject-categories/delete",
        json!({"id":"languages"}),
        "SUBJECT_CATEGORY_IN_USE",
    );
    denied(
        &mut db,
        "entities/grade-levels/delete",
        json!({"id":"g0"}),
        "GRADE_LEVEL_HAS_SUBJECTS",
    );
    denied(
        &mut db,
        "commands/remove-class-group",
        json!({"classGroupId":"a"}),
        "CLASS_GROUP_HAS_DEPENDENCIES",
    );
    denied(
        &mut db,
        "commands/remove-subject",
        json!({"subjectId":"literature"}),
        "CLASS_SUBJECT_HAS_DEPENDENCIES",
    );
    let mut class = request(&mut db, "GET", "entities/class-groups/a", json!({})).unwrap();
    class["gradeLevelId"] = json!("g1");
    denied(
        &mut db,
        "commands/create-class-group",
        class,
        "CLASS_GROUP_CURRICULUM_PLACEMENT_IMMUTABLE",
    );
    let edited = post(
        &mut db,
        "commands/update-class-group-configuration",
        json!({"classGroupId":"a","name":"West","capacity":3}),
    )
    .unwrap();
    assert_eq!(edited["capacity"], 3);
    post(
        &mut db,
        "commands/enroll-student",
        json!({"id":"e2","studentId":"s2","classGroupId":"a"}),
    )
    .unwrap();
    denied(
        &mut db,
        "commands/update-class-group-configuration",
        json!({"classGroupId":"a","capacity":1}),
        "CLASS_GROUP_CAPACITY_BELOW_ENROLLMENTS",
    );
    assert_eq!(
        request(&mut db, "GET", "entities/class-groups/a", json!({})).unwrap()["capacity"],
        3
    );
    assert_eq!(count_rows(&db, "class_subjects WHERE class='a'"), 1);
}

#[edaya_foundation::scenario]
fn making_an_optional_subject_required_updates_the_whole_roster_or_rolls_back() -> Result<()> {
    let mut db = curriculum_school();
    let edit = "commands/update-subject";
    let request = |revision: u32| json!({"subjectId":"literature","isOptional":false,"expectedParticipationRevisions":{"literature-a":revision}});
    denied(
        &mut db,
        edit,
        request(1),
        "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
    );
    db.execute_batch("CREATE TEMP TRIGGER stop_roster BEFORE INSERT ON subject_enrollments BEGIN SELECT RAISE(ABORT,'roster failure'); END;").unwrap();
    assert_eq!(post(&mut db, edit, request(0)), Err(Error::Storage));
    assert_eq!(
        count_rows(
            &db,
            "subjects WHERE id='literature' AND doc->>'$.isOptional'=1"
        ),
        1
    );
    assert_eq!(count_rows(&db, "subject_enrollments"), 0);
    db.execute_batch("DROP TRIGGER stop_roster").unwrap();
    assert_eq!(post(&mut db, edit, request(0))?["isOptional"], false);
    assert_eq!(
        count_rows(
            &db,
            "subject_enrollments WHERE offering='literature-a' AND placement='e1'"
        ),
        1
    );
    // Both the policy change and the new participation advance the roster.
    let mut revert = request(1);
    revert["isOptional"] = json!(true);
    denied(
        &mut db,
        edit,
        revert.clone(),
        "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
    );
    revert["expectedParticipationRevisions"]["literature-a"] = json!(2);
    assert_eq!(post(&mut db, edit, revert)?["isOptional"], true);
    Ok(())
}

#[edaya_foundation::scenario]
fn retiring_a_discipline_protects_existing_subjects_and_prevents_new_assignments() -> Result<()> {
    let mut db = curriculum_school();
    let discipline = "commands/configure-academic-discipline";
    let edit = "commands/update-subject";
    let create = "commands/configure-subject";
    let label = |active: bool| json!({"id":"humanities","name":"Humanities","isActive":active});
    post(&mut db, discipline, label(true))?;
    post(
        &mut db,
        edit,
        json!({"subjectId":"literature","disciplineId":"humanities"}),
    )?;
    post(&mut db, discipline, label(false))?;
    let renamed = post(
        &mut db,
        edit,
        json!({"subjectId":"literature","name":"Modern literature"}),
    )?;
    assert_eq!(renamed["disciplineId"], "humanities");
    let history = json!({"id":"history","name":"History","gradeLevelId":"g0","academicYearId":"y1","categoryId":"languages","disciplineId":"humanities","classSubjectIdsByClassGroupId":{"a":"history-a"}});
    denied(&mut db, create, history.clone(), "DISCIPLINE_INACTIVE");
    assert_eq!(count_rows(&db, "subjects WHERE id='history'"), 0);
    post(&mut db, discipline, label(true))?;
    let mut collision = history.clone();
    collision["classSubjectIdsByClassGroupId"]["a"] = json!("literature-a");
    denied(&mut db, create, collision, "DUPLICATE_ID");
    assert_eq!(count_rows(&db, "subjects WHERE id='history'"), 0);
    post(&mut db, create, history)?;
    assert_eq!(
        count_rows(
            &db,
            "class_subjects WHERE id='history-a' AND subject='history' AND class='a'"
        ),
        1
    );
    Ok(())
}
