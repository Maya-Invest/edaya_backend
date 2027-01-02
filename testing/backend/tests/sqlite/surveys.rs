use super::*;

pub(super) fn survey_response(db: &Database) -> Result<Value> {
    family_read(
        db,
        "commands/submit-family-feedback-response",
        json!({"requestId":"answer","campaignId":"c","targetId":"fft:c:lit-a","studentId":"s1","answers":{"q":4},"comment":"confidential"}),
        "y1",
    )
}

fn survey_tick(db: &Database, at: &str) -> Option<i64> {
    let repo = Store::open(FixtureSql(db), &SchoolId::new("eden").unwrap()).unwrap();
    let now = at.parse().unwrap();
    let next = edaya_school::services::feedback::advance(&repo, now).unwrap();
    edaya_school::services::notifications::materialize(&repo, now).unwrap();
    next
}

pub(super) use helpers::survey;

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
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

#[edaya_foundation::scenario]
fn campaign_history_handles_timestamp_ties_and_binds_cursors_to_the_search() {
    let mut db = survey();
    db.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<31)
        INSERT INTO feedback_rounds(doc) SELECT json_set(doc,'$.id',printf('campaign-%02d',n.i),'$.title',printf('Fall %02d',n.i))
        FROM feedback_rounds,n WHERE id='c'").unwrap();
    let history = "staff/feedback/history";
    let search = json!({"academicYearId":"y1","q":"fALL"});
    let first = request(&mut db, "GET", history, search.clone()).unwrap();
    assert_eq!(first["total"], 31);
    assert_eq!(first["items"].as_array().unwrap().len(), 30);
    assert!(first["nextCursor"].is_string());
    let mut next = search.clone();
    next["cursor"] = first["nextCursor"].clone();
    let last = request(&mut db, "GET", history, next.clone()).unwrap();
    assert_eq!(last["items"].as_array().unwrap().len(), 1);
    assert!(last["nextCursor"].is_null());
    next["q"] = json!("feedback");
    assert!(matches!(
        request(&mut db, "GET", history, next),
        Err(Error::Invalid(_))
    ));
    let export = request(&mut db, "GET", "staff/feedback/history/export", search).unwrap();
    let mut all = first["items"].as_array().unwrap().clone();
    all.extend_from_slice(last["items"].as_array().unwrap());
    assert_eq!(json!(all), export["items"]);
    assert_eq!(
        request(
            &mut db,
            "GET",
            history,
            json!({"academicYearId":"y1","q":"draft"})
        )
        .unwrap()["total"],
        32
    );
}

fn transition(db: &mut Database, action: &str) -> Result<Value> {
    post(
        db,
        &format!("commands/{action}-family-feedback-campaign"),
        json!({"requestId":action,"id":"c"}),
    )
}

#[edaya_foundation::scenario]
fn only_eligible_children_can_answer_and_a_completed_form_returns_a_receipt_without_answers()
-> Result<()> {
    let mut db = survey();
    let list = |db: &Database, child: &str| {
        family_read(
            db,
            "queries/list-guardian-family-feedback-campaigns",
            json!({"studentId":child}),
            "y1",
        )
    };
    let form = |db: &Database, child: &str| {
        family_read(
            db,
            "queries/get-guardian-family-feedback-questionnaire",
            json!({"campaignId":"c","targetId":"fft:c:lit-a","studentId":child,"locale":"fr"}),
            "y1",
        )
    };
    assert_eq!(list(&db, "s1")?, json!([]));
    transition(&mut db, "open")?;
    assert_eq!(list(&db, "s2")?, json!([]));
    assert!(matches!(
        form(&db, "s2"),
        Err(Error::Conflict("FAMILY_FEEDBACK_ELIGIBILITY_DENIED", _))
    ));
    assert_eq!(form(&db, "unlinked"), Err(Error::Forbidden));
    assert_eq!(list(&db, "s1")?[0]["pendingTargets"], 1);
    let open = form(&db, "s1")?;
    assert_eq!(open["slotState"], "open");
    assert_eq!(open["questions"][0]["id"], "q");
    let answer = |db: &Database, score: i32, comment: &str| {
        family_read(
            db,
            "commands/submit-family-feedback-response",
            json!({"requestId":"retry","campaignId":"c","targetId":"fft:c:lit-a","studentId":"s1","answers":{"q":score},"comment":comment}),
            "y1",
        )
    };
    for (score, text) in [(6, String::new()), (2, "😀".repeat(1001))] {
        assert!(matches!(
            answer(&db, score, &text),
            Err(Error::Conflict("FAMILY_FEEDBACK_ANSWER_INVALID", _))
        ));
    }
    assert_eq!(count_rows(&db, "feedback_responses"), 0);
    survey_response(&db)?;
    assert_eq!(answer(&db, 1, "different")?["alreadyCompleted"], true);
    assert_eq!(count_rows(&db, "feedback_responses"), 1);
    assert_eq!(list(&db, "s1")?[0]["completedTargets"], 1);
    let completed = form(&db, "s1")?;
    assert_eq!(completed["receipt"]["status"], "completed");
    assert_eq!(completed["slotId"], open["slotId"]);
    for field in ["questions", "answers", "comment"] {
        assert!(completed.get(field).is_none());
    }
    transition(&mut db, "close")?;
    assert!(matches!(
        family_read(
            &db,
            "commands/submit-family-feedback-response",
            json!({"requestId":"late","campaignId":"c","targetId":"fft:c:lit-a","studentId":"s1","answers":{"q":2}}),
            "y1"
        ),
        Err(Error::Conflict("FAMILY_FEEDBACK_CLOSED", _))
    ));
    Ok(())
}

#[edaya_foundation::scenario]
fn teacher_results_require_publication_and_preserve_suppression_after_purge() -> Result<()> {
    let mut db = survey();
    let read = |db: &mut Database| {
        teacher_request(
            db,
            "POST",
            "queries/get-teacher-family-feedback-result",
            json!({"targetId":"fft:c:lit-a"}),
        )
    };
    let list = |db: &mut Database, class: &str| {
        teacher_request(
            db,
            "POST",
            "queries/list-teacher-family-feedback-results",
            json!({"classGroupId":class}),
        )
    };
    let theme = |db: &mut Database| {
        post(
            db,
            "commands/save-family-feedback-theme-draft",
            json!({"requestId":"draft","campaignId":"c","targetId":"fft:c:lit-a","themeDraft":"Working notes"}),
        )
    };
    transition(&mut db, "open")?;
    survey_response(&db)?;
    assert!(matches!(
        theme(&mut db),
        Err(Error::Conflict("FAMILY_FEEDBACK_LIFECYCLE_INVALID", _))
    ));
    assert_eq!(read(&mut db), Err(Error::Forbidden));
    transition(&mut db, "close")?;
    theme(&mut db)?;
    assert_eq!(list(&mut db, "a")?, json!([]));
    transition(&mut db, "publish")?;
    assert_eq!(list(&mut db, "b")?, json!([]));
    let report = read(&mut db)?;
    assert_eq!(list(&mut db, "a")?, json!([report]));
    assert_eq!(report["overallSuppressed"], true);
    assert_eq!(report["completedSlotCount"], 1);
    assert!(!report.to_string().contains("confidential"));
    assert!(report.get("studentId").is_none());
    let brief = teacher_request(&mut db, "GET", "teacher/feedback/summaries", json!({}))?;
    assert_eq!(brief["items"][0]["overallSuppressed"], true);
    assert!(brief["items"][0].get("themes").is_none());
    assert!(brief["items"][0].get("questions").is_none());
    survey_tick(&db, "2026-12-01T10:00:00Z");
    assert_eq!(count_rows(&db, "feedback_responses"), 0);
    assert_eq!(read(&mut db)?, report);
    Ok(())
}

#[edaya_foundation::scenario]
fn campaign_counts_and_moderation_follow_each_target_before_and_after_purge() -> Result<()> {
    let mut db = survey();
    let detail = |db: &mut Database| {
        post(
            db,
            "queries/get-family-feedback-campaign",
            json!({"id":"c"}),
        )
    };
    let list =
        |db: &mut Database, filter| post(db, "queries/list-family-feedback-campaigns", filter);
    for path in [
        "queries/get-family-feedback-campaign",
        "queries/list-family-feedback-campaigns",
    ] {
        assert_eq!(
            teacher_request(&mut db, "POST", path, json!({"id":"c"})),
            Err(Error::Forbidden)
        );
    }
    let draft = detail(&mut db)?;
    assert_eq!(draft["targets"], json!([]));
    assert_eq!(draft["targetCount"], 0);
    assert_eq!(draft["eligibleSlotCount"], 0);
    assert_eq!(draft["completedSlotCount"], 0);
    assert_eq!(
        list(&mut db, json!({"status":"draft"}))?[0]["targetCount"],
        0
    );
    transition(&mut db, "open")?;
    post(
        &mut db,
        "commands/update-family-feedback-template",
        json!({"id":"f","requestId":"change","title":"Revised","allowComment":false}),
    )?;
    db.execute_batch(
        "INSERT INTO teachers(doc)
         SELECT json_set(doc,'$.id','own','$.identifier','own','$.subjectId','owner')
         FROM teachers WHERE id='teacher-id';
         INSERT INTO feedback_targets(doc)
         SELECT json_set(doc,'$.id','empty','$.subjectNameSnapshot','Art','$.teacherId','own')
         FROM feedback_targets WHERE id='fft:c:lit-a';
         INSERT INTO feedback_targets(doc)
         SELECT json_set(doc,'$.id','open','$.subjectNameSnapshot','Music')
         FROM feedback_targets WHERE id='fft:c:lit-a';
         INSERT INTO feedback_slots(doc)
         SELECT json_set(doc,'$.id','pending','$.targetId','open') FROM feedback_slots;
         INSERT INTO feedback_slots(doc)
         SELECT json_set(doc,'$.id','second','$.studentId','s2') FROM feedback_slots
         WHERE target='fft:c:lit-a';",
    )
    .unwrap();
    survey_response(&db)?;
    transition(&mut db, "close")?;
    db.execute_batch(
        "UPDATE feedback_targets SET doc=json_set(doc,'$.themeDraft','Working notes')",
    )
    .unwrap();

    for (published, purged) in [(false, false), (true, false), (true, true)] {
        if purged {
            survey_tick(&db, "2026-12-01T10:00:00Z");
        } else if published {
            transition(&mut db, "publish")?;
        }
        let result = detail(&mut db)?;
        assert_eq!(result["templateTitle"], "Feedback");
        assert_eq!(result["allowComment"], true);
        assert_eq!(result["template"]["title"], "Revised");
        assert_eq!(result["template"]["allowComment"], false);
        assert_eq!(result["templateSnapshot"]["title"], "Feedback");
        assert!(!result.to_string().contains("confidential"));
        let targets = result["targets"].as_array().unwrap();
        assert_eq!(targets.len(), 3);
        for (t, (id, slots, completed, comments)) in targets.iter().zip([
            ("empty", 0, 0, 0),
            ("fft:c:lit-a", 2, 1, i32::from(!purged)),
            ("open", 1, 0, 0),
        ]) {
            assert_eq!(t["id"], id);
            assert_eq!(t["eligibleSlotCount"], slots);
            assert_eq!(t["completedSlotCount"], completed);
            assert_eq!(t["commentCount"], comments);
            assert_eq!(t["hasSnapshot"], published);
            assert_eq!(t["canModerate"], id != "empty");
            if id == "empty" {
                assert!(t.get("themeDraft").is_none());
            } else {
                assert_eq!(t["themeDraft"], "Working notes");
            }
        }
        assert_eq!(result["targetCount"], 3);
        assert_eq!(result["eligibleSlotCount"], 3);
        assert_eq!(result["completedSlotCount"], 1);
        // A matching teacher selects the campaign. Its totals include all teachers.
        let mut expected = result;
        for key in ["targets", "template", "templateSnapshot"] {
            expected.as_object_mut().unwrap().remove(key);
        }
        assert_eq!(
            list(
                &mut db,
                json!({"teacherId":"own","academicYearId":"y1","campaignId":"c"})
            )?,
            json!([expected]),
        );
    }
    for filter in [
        json!({"teacherId":"unknown"}),
        json!({"academicYearId":"other"}),
        json!({"campaignId":"other"}),
        json!({"status":"draft"}),
    ] {
        assert_eq!(list(&mut db, filter)?, json!([]));
    }
    db.execute_batch(
        "UPDATE feedback_targets SET doc=json_set(doc,'$.teacherId','missing') WHERE id='empty'",
    )
    .unwrap();
    assert_eq!(detail(&mut db), Err(Error::Forbidden));
    Ok(())
}
