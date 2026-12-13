use super::*;
use edaya_school::{
    domain::notifications::messaging::Account, ports::communications::Communications,
};

#[test]
fn announcement_delivery_rolls_back_and_deduplicates_audiences_by_profile() {
    let mut db = curriculum_school();
    post(
        &mut db,
        "commands/create-announcement",
        json!({"id":"école:open","schoolId":"eden","title":"School","content":"Opens tomorrow"}),
    )
    .unwrap();
    for (id, kind, target) in [
        ("t1", "class_group", Some("a")),
        ("t2", "grade_level", Some("g0")),
        ("t3", "staff_member", Some("staff-id")),
        ("t4", "all_guardians", None),
    ] {
        post(
            &mut db,
            "commands/add-target",
            json!({"id":id,"announcementId":"école:open","targetKind":kind,"targetId":target}),
        )
        .unwrap();
    }
    let publish = "commands/publish-announcement";
    let cmd = json!({"announcementId":"école:open"});
    db.execute_batch("CREATE TRIGGER disrupt BEFORE INSERT ON notification_outbox WHEN new.delivery LIKE '%:teacher:%' BEGIN SELECT RAISE(ABORT,'stop');END;").unwrap();
    assert_eq!(post(&mut db, publish, cmd.clone()), Err(Error::Storage));
    assert_eq!(
        count_rows(&db, "announcements WHERE doc->>'$.status'='draft'"),
        1
    );
    assert_eq!(count_rows(&db, "message_deliveries"), 0);
    assert_eq!(count_rows(&db, "notification_outbox"), 0);
    db.execute_batch("DROP TRIGGER disrupt").unwrap();
    let published = post(&mut db, publish, cmd.clone()).unwrap();
    assert_eq!(post(&mut db, publish, cmd).unwrap(), published);
    assert_eq!(count_rows(&db, "notification_outbox"), 3);
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE subject='owner'"),
        2
    );
    assert_eq!(
        count_rows(
            &db,
            "message_deliveries WHERE id='delivery:v2:eden:%C3%A9cole%3Aopen:owner:guardian:guardian-id'"
        ),
        1
    );
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE kind='teacher'"),
        1
    );
}

#[test]
fn announcements_check_all_targets_before_granting_class_publication() {
    let mut db = curriculum_school();
    post(
        &mut db,
        "commands/create-announcement",
        json!({"id":"n","schoolId":"eden","title":"News","content":"Semester"}),
    )
    .unwrap();
    post(
        &mut db,
        "commands/add-target",
        json!({"id":"t1","announcementId":"n","targetKind":"class_group","targetId":"a"}),
    )
    .unwrap();
    post(
        &mut db,
        "commands/add-target",
        json!({"id":"t2","announcementId":"n","targetKind":"school"}),
    )
    .unwrap();
    db.execute_batch(r#"UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId');UPDATE profiles SET doc=json_set(doc,'$.grants',json('[{"permission":"COMMUNICATION_SEND","source":"manual","academicYearId":"y1","scopes":[{"kind":"class_group","classGroupId":"a"}]},{"permission":"COMMUNICATION_DRAFT_MANAGE","source":"manual","scopes":[{"kind":"school"}]}]')) WHERE kind='staff'"#).unwrap();
    let publish = "commands/publish-announcement";
    let cmd = json!({"announcementId":"n"});
    assert_eq!(post(&mut db, publish, cmd.clone()), Err(Error::Forbidden));
    assert_eq!(count_rows(&db, "message_deliveries"), 0);
    post(
        &mut db,
        "commands/remove-announcement-target",
        json!({"announcementTargetId":"t2"}),
    )
    .unwrap();
    post(&mut db, publish, cmd).unwrap();
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE kind='guardian'"),
        1
    );
    assert_eq!(
        count_rows(&db, "message_deliveries WHERE kind='teacher'"),
        1
    );
    assert_eq!(count_rows(&db, "message_deliveries WHERE kind='staff'"), 0);
}

#[test]
fn announcement_reads_and_dispatch_follow_live_membership_and_expiry() -> Result<()> {
    let mut db = curriculum_school();
    db.execute_batch("INSERT INTO account_languages(subject,locale,revision) VALUES('owner','en',1),('t-account','fr',1)").unwrap();
    post(
        &mut db,
        "commands/create-announcement",
        json!({
            "id":"news","schoolId":"eden","title":"School","content":"Tomorrow",
            "status":"draft","expiresAt":"2026-10-01"
        }),
    )?;
    for (id, kind, target) in [
        ("class", "class_group", "a"),
        ("grade", "grade_level", "g0"),
    ] {
        post(
            &mut db,
            "commands/add-target",
            json!({
                "id":id, "announcementId":"news","targetKind":kind,"targetId":target
            }),
        )?;
    }
    post(
        &mut db,
        "commands/publish-announcement",
        json!({"announcementId":"news"}),
    )?;
    let guardian = profile(Kind::Guardian, "guardian-id", "owner")?;
    let teacher = profile(Kind::Teacher, "teacher-id", "t-account")?;
    let repo = Store::open(Native(&db), &guardian.school_id)?;
    let year = YearId::new("y1")?;
    let now: Instant = "2026-09-01T09:00:00Z".parse().unwrap();
    let expiry: Instant = "2026-10-01T00:00:00Z".parse().unwrap();
    let allowed = |p: &Profile, year: &YearId, at| {
        repo.is_recipient(
            "news",
            Some(year),
            at,
            &Account {
                kind: p.kind,
                school_id: p.school_id.clone(),
                profile_id: p.actor_id.clone(),
                subject_id: p.subject_id.clone(),
            },
        )
    };
    assert_eq!(
        repo.recipients_with_locales("news", Some(&year), now)?
            .len(),
        2
    );
    for (person, locale) in [(&guardian, "en"), (&teacher, "fr")] {
        let language: String = db
            .query_row(
                "SELECT trail->>'$.snapshot.language' FROM message_deliveries WHERE recipient=?",
                [person.actor_id.as_str()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(language, locale);
        assert_eq!(repo.personal_targets(person, Some(&year), now)?.len(), 2);
        assert!(allowed(person, &year, now)?);
        assert!(!allowed(person, &YearId::new("other")?, now)?);
        assert!(!allowed(person, &year, expiry)?);
        assert!(
            repo.personal_targets(person, Some(&year), expiry)?
                .is_empty()
        );
    }
    assert!(!allowed(
        &profile(Kind::Guardian, "guardian-id", "different")?,
        &year,
        now
    )?);
    assert!(repo.announcements(Some(&[]))?.is_empty());
    db.execute_batch(
        "DELETE FROM guardian_links WHERE student='s1';
                      UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended')",
    )
    .unwrap();
    assert!(!allowed(&guardian, &year, now)?);
    assert!(!allowed(&teacher, &year, now)?);
    assert!(
        repo.recipients_with_locales("news", Some(&year), now)?
            .is_empty()
    );
    Ok(())
}
