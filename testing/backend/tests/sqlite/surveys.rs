use super::*;

fn survey_response(db: &Connection) -> Result<Value> {
    family_read(
        db,
        "commands/submit-family-feedback-response",
        json!({"requestId":"answer","campaignId":"c","targetId":"fft:c:lit-a","studentId":"s1","answers":{"q":4},"comment":"confidential"}),
        "y1",
    )
}

fn survey_tick(db: &Connection, at: &str) -> Option<i64> {
    let repo = Store::open(Native(db), &SchoolId::new("eden").unwrap()).unwrap();
    let now = at.parse().unwrap();
    let next = edaya_school::services::feedback::advance(&repo, now).unwrap();
    edaya_school::services::notifications::materialize(&repo, now).unwrap();
    next
}

fn survey() -> Connection {
    let mut db = school();
    db.execute_batch("UPDATE school SET doc=json_set(doc,'$.ownerSubjectId','owner')")
        .unwrap();
    enroll(&mut db);
    choose_subject(&db, "literature-a", "e1");
    post(&mut db,"commands/create-family-feedback-template",json!({"requestId":"f","id":"f","title":"Feedback","allowComment":true,"questions":[{"id":"q","order":1,"label":"Pace"}]})).unwrap();
    post(&mut db,"commands/create-family-feedback-campaign",json!({"requestId":"c","id":"c","title":"Autumn","templateId":"f","academicPeriodId":"p1","academicYearId":"y1","classGroupIds":["a","a"],"opensAt":"2026-09-01T08:30:00Z","closesAt":"2026-09-09T08:30:00Z"})).unwrap();
    db
}

#[test]
fn feedback_launch_and_publication_are_atomic_and_moderation_excludes_own_subject() {
    let mut db = survey();
    db.execute_batch("CREATE TRIGGER stop_open BEFORE INSERT ON feedback_slots BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let open = "commands/open-family-feedback-campaign";
    let cmd = json!({"requestId":"open","id":"c"});
    assert_eq!(post(&mut db, open, cmd.clone()), Err(Error::Storage));
    assert_eq!(count_rows(&db, "feedback_targets"), 0);
    db.execute_batch("DROP TRIGGER stop_open").unwrap();
    let started = post(&mut db, open, cmd).unwrap();
    assert_eq!(started["eligibleSlotCount"], 1);
    assert_eq!(count_rows(&db, "family_feedback_open"), 1);
    post(
        &mut db,
        "commands/update-family-feedback-template",
        json!({"id":"f","requestId":"disable","allowComment":false}),
    )
    .unwrap();
    let receipt = survey_response(&db).unwrap();
    assert_eq!(receipt["alreadyCompleted"], false);
    assert_eq!(count_rows(&db, "family_feedback_open"), 0);
    assert_eq!(survey_response(&db).unwrap(), receipt);
    assert_eq!(count_rows(&db, "feedback_responses"), 1);
    assert_eq!(
        count_rows(&db, "command_receipts WHERE result LIKE '%confidential%'"),
        0
    );
    db.execute_batch("UPDATE teachers SET doc=json_set(doc,'$.subjectId','owner')")
        .unwrap();
    let comments = "queries/list-family-feedback-comments";
    let target = json!({"campaignId":"c","targetId":"fft:c:lit-a"});
    assert_eq!(
        post(&mut db, comments, target.clone()),
        Err(Error::Forbidden)
    );
    assert_eq!(count_rows(&db, "feedback_comment_audit"), 0);
    db.execute_batch("UPDATE teachers SET doc=json_set(doc,'$.subjectId','t-account'); DELETE FROM guardian_links WHERE student='s1'").unwrap();
    assert_eq!(survey_response(&db), Err(Error::Forbidden));
    let read = post(&mut db, comments, target).unwrap();
    assert_eq!(read["comments"][0]["comment"], "confidential");
    assert!(read["comments"][0].get("studentId").is_none());
    assert_eq!(count_rows(&db, "feedback_comment_audit"), 1);
    post(
        &mut db,
        "commands/close-family-feedback-campaign",
        json!({"id":"c","requestId":"close"}),
    )
    .unwrap();
    db.execute_batch("CREATE TRIGGER stop_publish BEFORE INSERT ON feedback_outbox BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let publish = "commands/publish-family-feedback-campaign";
    let cmd = json!({"requestId":"publish","id":"c"});
    assert_eq!(post(&mut db, publish, cmd.clone()), Err(Error::Storage));
    assert_eq!(count_rows(&db, "feedback_snapshots"), 0);
    db.execute_batch("DROP TRIGGER stop_publish").unwrap();
    post(&mut db, publish, cmd).unwrap();
    let review = "queries/get-family-feedback-aggregate-review";
    let before = post(&mut db, review, json!({"campaignId":"c"})).unwrap();
    assert_eq!(before["targets"][0]["overallSuppressed"], true);
    assert!(survey_tick(&db, "2026-12-01T10:00:00Z").is_none());
    assert_eq!(count_rows(&db, "feedback_responses"), 0);
    assert_eq!(
        count_rows(
            &db,
            "feedback_slots WHERE doc->>'$.completingGuardianId' IS NOT NULL"
        ),
        0
    );
    assert_eq!(
        post(&mut db, review, json!({"campaignId":"c"})).unwrap(),
        before
    );
}

#[test]
fn unrelated_school_alarms_do_not_open_a_campaign_before_the_cron_tick() {
    let mut db = survey();
    post(
        &mut db,
        "commands/schedule-family-feedback-campaign",
        json!({"id":"c","requestId":"schedule"}),
    )
    .unwrap();
    db.execute("UPDATE feedback_rounds SET doc=json_set(doc,'$.updatedAt','2026-09-01T08:31:01.000Z') WHERE id='c'", []).unwrap();
    let next: Instant = "2026-09-01T08:35:00Z".parse().unwrap();
    assert_eq!(
        survey_tick(&db, "2026-09-01T08:34:59Z"),
        Some(next.timestamp_millis())
    );
    assert_eq!(
        count_rows(&db, "feedback_rounds WHERE doc->>'$.status'='scheduled'"),
        1
    );
    survey_tick(&db, "2026-09-01T08:35:00Z");
    assert_eq!(
        count_rows(&db, "feedback_rounds WHERE doc->>'$.status'='open'"),
        1
    );
}

#[test]
fn feedback_schedule_deduplicates_due_reminders_and_purges_on_time() {
    let mut db = survey();
    post(
        &mut db,
        "commands/schedule-family-feedback-campaign",
        json!({"id":"c","requestId":"schedule"}),
    )
    .unwrap();
    for (at, next) in [
        ("2026-09-01T08:29:00Z", "2026-09-01T08:30:00Z"),
        ("2026-09-01T08:30:00Z", "2026-09-05T08:30:00Z"),
        ("2026-09-05T08:30:00Z", "2026-09-07T08:30:00Z"),
        ("2026-09-07T08:30:00Z", "2026-09-09T08:30:00Z"),
        ("2026-09-09T08:30:00Z", "2026-11-24T08:30:00Z"),
        ("2026-11-24T08:30:00Z", "2026-12-08T08:30:00Z"),
    ] {
        let expected = Some(next.parse::<Instant>().unwrap().timestamp_millis());
        assert_eq!(survey_tick(&db, at), expected);
        assert_eq!(survey_tick(&db, at), expected);
    }
    assert_eq!(count_rows(&db, "feedback_outbox"), 4);
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE doc->>'$.eventKey'='family_feedback.reminder' AND kind='guardian' AND doc->>'$.body' LIKE '%1 questionnaire%' AND doc->>'$.sourceKey' IN('family_feedback.reminder:c:mid','family_feedback.reminder:c:final')"
        ),
        2
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE doc->>'$.eventKey'='family_feedback.purge_reminder' AND kind='staff' AND doc->>'$.sourceKey'='family_feedback.purge_reminder:c' AND doc->>'$.body' LIKE '%8 déc. 2026%'"
        ),
        1
    );
    assert_eq!(count_rows(&db, "family_feedback_open"), 0);
    assert_eq!(survey_tick(&db, "2026-12-08T08:30:00Z"), None);
    assert_eq!(
        count_rows(
            &db,
            "feedback_rounds WHERE doc->>'$.answersPurgedAt' IS NOT NULL"
        ),
        1
    );
}
