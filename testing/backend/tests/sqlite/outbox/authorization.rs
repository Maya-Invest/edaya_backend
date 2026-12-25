use super::*;

#[edaya_foundation::scenario]
fn feedback_reminder_is_suppressed_after_the_last_slot_is_filled() -> Result<()> {
    for respond in [false, true] {
        let mut db = surveys::survey();
        post(
            &mut db,
            "commands/open-family-feedback-campaign",
            json!({"requestId":"open","id":"c"}),
        )?;
        let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
        let candidate = repo.next_delivery()?.expect("guardian opening notice");
        let id = candidate.id.clone();
        if respond {
            surveys::survey_response(&db)?;
            assert!(reserve(&repo, candidate, contacts(), at())?.is_none());
            assert_eq!(
                repo.delivery(&id)?.unwrap().message.summary.status,
                delivery::Status::Cancelled
            );
        } else {
            let send = reserve(&repo, candidate, contacts(), at())?.expect("open slot");
            assert_eq!(send.route.as_deref(), Some("/inbox/avis"));
            assert_eq!(send.event, "family_feedback.opened");
        }
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn event_reminders_wait_for_the_window_and_recheck_the_current_class_and_end_date() -> Result<()> {
    for (change, date, eligible) in [
        ("", "2026-09-04T09:30:00Z", true),
        ("DELETE FROM guardian_links", "2026-09-04T09:30:00Z", false),
        ("", "2026-09-09T09:30:00Z", false),
    ] {
        let mut db = curriculum_school();
        post(
            &mut db,
            "commands/create-calendar-event",
            json!({"schoolId":"eden","academicYearId":"y1","scopeKind":"grade_level","scopeId":"g0","id":"trip","kind":"event","title":"Excursion","isNonSchoolDay":false,"startDate":"2026-09-05","endDate":"2026-09-06"}),
        )?;
        let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
        assert!(
            reserve(
                &repo,
                repo.next_delivery()?.expect("scheduled reminder"),
                contacts(),
                at()
            )?
            .is_none()
        );
        db.execute_batch(change).unwrap();
        let send = reserve(
            &repo,
            repo.next_delivery()?.unwrap(),
            contacts(),
            date.parse().unwrap(),
        )?;
        assert_eq!(send.is_some(), eligible, "{date} {change}");
        if let Some(send) = send {
            assert_eq!(send.event, "calendar.event_reminder");
            assert!(send.content.title.contains("Excursion"));
        }
    }
    Ok(())
}
#[edaya_foundation::scenario]
fn homework_reminders_stop_after_completion_deadline_or_change_of_student_account() -> Result<()> {
    for (change, date, eligible) in [
        ("", "2026-09-04T09:30:00Z", true),
        (
            "UPDATE students SET doc=json_set(doc,'$.subjectId','different') WHERE id='s1'",
            "2026-09-04T09:30:00Z",
            false,
        ),
        (
            "UPDATE assessment_events SET doc=json_set(doc,'$.completedAt','2026-09-04T09:00:00Z') WHERE id='work'",
            "2026-09-04T09:30:00Z",
            false,
        ),
        ("", "2026-09-08T09:30:00Z", false),
    ] {
        let mut db = marks_db();
        db.execute_batch(
            "UPDATE students SET doc=json_set(doc,'$.subjectId','student-user') WHERE id='s1'",
        )
        .unwrap();
        teacher_request(
            &mut db,
            "POST",
            "commands/create-assessment",
            json!({"id":"work","classGroupId":"a","classSubjectId":"literature-a","periodId":"p1","kind":"homework","maxScore":20,"title":"Read","dueAt":"2026-09-06T12:00:00Z"}),
        )?;
        let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
        let candidate = repo.next_delivery()?.expect("homework notice");
        assert_eq!(candidate.account.kind, Kind::Student);
        db.execute_batch(change).unwrap();
        let send = reserve(&repo, candidate, contacts(), date.parse().unwrap())?;
        assert_eq!(send.is_some(), eligible, "{change} {date}");
        if let Some(send) = send {
            assert_eq!(send.event, "assessment.due_soon");
        }
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn changing_consent_between_email_and_sms_skips_only_the_pending_channel() -> Result<()> {
    let db = queued();
    db.execute_batch("UPDATE notification_settings SET doc=json_set(doc,'$.attendanceRecorded.enable_sms',json('true'))").unwrap();
    let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
    let mut both = contacts();
    both.policy
        .allowed_channels
        .push(serde_json::from_value(json!("sms")).unwrap());
    both.primary.phone = Some("+12345678901".into());
    both.preferences = Some(messaging::Settings {
        phone_enabled: true,
        phone_method: messaging::Method::Sms,
        ..Default::default()
    });
    let first = reserve(&repo, repo.next_delivery()?.unwrap(), both, at())?.unwrap();
    assert_eq!(first.method, "email");
    assert!(finish(
        &repo,
        &first,
        Acknowledgment::Accepted {
            provider_message_id: "email-receipt".into()
        },
        at()
    )?);
    let again = repo.next_delivery()?.expect("pending SMS");
    assert!(reserve(&repo, again, contacts(), at())?.is_none());
    let row = repo.delivery(&first.delivery_id)?.unwrap();
    let outcomes = row.outcomes();
    assert_eq!(outcomes.len(), 2);
    assert_eq!(
        outcomes[0].confirmation,
        delivery::Confirmation::AcceptedOnly
    );
    assert_eq!(outcomes[1].confirmation, delivery::Confirmation::Skipped);
    assert_eq!(
        outcomes[1].skip_reason.as_deref(),
        Some("RECIPIENT_UNAVAILABLE")
    );
    assert_eq!(row.message.summary.status, delivery::Status::Sent);
    assert!(repo.next_delivery()?.is_none());
    Ok(())
}

fn teacher_push() -> Contacts {
    let mut current = contacts();
    current
        .policy
        .allowed_channels
        .push(platform::Channel::Push);
    current.preferences = Some(messaging::Settings {
        push_enabled: true,
        email_enabled: false,
        ..Default::default()
    });
    current
}

fn register(db: &mut Database, token: &str) -> Result<Value> {
    teacher_request(
        db,
        "POST",
        "commands/register-push-device",
        json!({"appId":"teacher","installationId":"teacher-tablet","token":token}),
    )
}

#[edaya_foundation::scenario]
fn queued_conversations_follow_device_rotation_and_cannot_outlive_the_teaching_assignment()
-> Result<()> {
    for active in [true, false] {
        let mut db = school();
        enroll(&mut db);
        register(&mut db, "first-token")?;
        let thread = family_read(
            &db,
            "commands/start-conversation",
            json!({"requestId":"family","destination":"teacher","studentId":"s1","teacherId":"teacher-id","body":"When?","subject":"Trip"}),
            "y1",
        )?;
        let id = SchoolId::new("eden")?;
        let candidate = Store::open(FixtureSql(&db), &id)?
            .next_delivery()?
            .expect("new message");
        register(&mut db, "replacement-token")?;
        if !active {
            db.execute_batch("UPDATE teacher_assignments SET doc=json_set(doc,'$.status','ended')")
                .unwrap();
        }
        let repo = Store::open(FixtureSql(&db), &id)?;
        let delivery = candidate.id.clone();
        let send = reserve(&repo, candidate, teacher_push(), at())?;
        if active {
            let send = send.expect("current teacher should receive the conversation");
            assert_eq!(send.method, "push");
            assert_eq!(send.destination, "replacement-token");
            assert_eq!(
                send.route.unwrap(),
                format!("/inbox/conversation/{}", thread["id"].as_str().unwrap())
            );
        } else {
            assert!(send.is_none());
            assert_eq!(
                repo.delivery(&delivery)?.unwrap().message.summary.status,
                delivery::Status::Cancelled
            );
        }
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn a_teacher_gets_push_until_they_turn_it_off_or_the_school_blocks_it() -> Result<()> {
    for (saved, allowed, sent) in [
        (None, true, true),
        (Some(true), true, true),
        (Some(false), true, false),
        (None, false, false),
    ] {
        let mut db = school();
        enroll(&mut db);
        register(&mut db, "teacher-token")?;
        family_read(
            &db,
            "commands/start-conversation",
            json!({"requestId":"family","destination":"teacher","studentId":"s1","teacherId":"teacher-id","body":"When?","subject":"Trip"}),
            "y1",
        )?;
        let repo = Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?;
        let candidate = repo.next_delivery()?.expect("new message");
        assert_eq!(candidate.account.kind, Kind::Teacher);
        let mut current = contacts();
        current.primary.email = None;
        let channels = &mut current.policy.allowed_channels;
        channels.retain(|c| *c != platform::Channel::Push);
        if allowed {
            channels.push(platform::Channel::Push);
        }
        current.preferences = saved.map(|push_enabled| messaging::Settings {
            push_enabled,
            ..Default::default()
        });
        let send = reserve(&repo, candidate, current, at())?;
        assert_eq!(
            send.map(|s| (s.method, s.destination)),
            sent.then(|| ("push".into(), "teacher-token".into())),
            "saved {saved:?}, allowed {allowed}"
        );
    }
    Ok(())
}

#[edaya_foundation::scenario]
fn feedback_release_routes_the_teacher_to_results_without_disclosing_the_family_answer()
-> Result<()> {
    let mut db = surveys::survey();
    register(&mut db, "teacher-token")?;
    post(
        &mut db,
        "commands/open-family-feedback-campaign",
        json!({"requestId":"open","id":"c"}),
    )?;
    surveys::survey_response(&db)?;
    let id = SchoolId::new("eden")?;
    {
        let repo = Store::open(FixtureSql(&db), &id)?;
        assert!(reserve(&repo, repo.next_delivery()?.unwrap(), contacts(), at())?.is_none());
    }
    for action in ["close", "publish"] {
        post(
            &mut db,
            &format!("commands/{action}-family-feedback-campaign"),
            json!({"requestId":action,"id":"c"}),
        )?;
    }
    let repo = Store::open(FixtureSql(&db), &id)?;
    let candidate = repo.next_delivery()?.expect("results ready");
    assert_eq!(candidate.account.kind, Kind::Teacher);
    let send = reserve(&repo, candidate, teacher_push(), at())?.unwrap();
    assert_eq!(send.route.as_deref(), Some("/evaluations/avis"));
    assert_eq!(send.destination, "teacher-token");
    assert!(!json!(send).to_string().contains("confidential"));
    Ok(())
}

#[edaya_foundation::scenario]
fn staff_notices_resolve_the_current_contact_and_stop_on_archive_or_expiry() -> Result<()> {
    for (archive, when, sendable) in [
        (false, "2026-09-02T09:00:00Z", true),
        (true, "2026-09-02T09:00:00Z", false),
        (false, "2026-10-02T09:00:00Z", false),
    ] {
        let mut db = curriculum_school();
        post(
            &mut db,
            "commands/create-announcement",
            json!({"id":"notice","schoolId":"eden","title":"Travel","content":"Meeting","expiresAt":"2026-10-01"}),
        )?;
        post(
            &mut db,
            "commands/add-target",
            json!({"id":"t","announcementId":"notice","targetKind":"staff_member","targetId":"staff-id"}),
        )?;
        let notice = json!({"announcementId":"notice"});
        post(&mut db, "commands/publish-announcement", notice.clone())?;
        let id = SchoolId::new("eden")?;
        let candidate = Store::open(FixtureSql(&db), &id)?.next_delivery()?.unwrap();
        assert_eq!(candidate.account.kind, Kind::Staff);
        db.execute_batch("UPDATE staff_members SET doc=json_set(doc,'$.notificationEmail','office@example.test') WHERE id='staff-id'").unwrap();
        if archive {
            post(&mut db, "commands/archive-announcement", notice)?;
        }
        let repo = Store::open(FixtureSql(&db), &id)?;
        let result = reserve(&repo, candidate, contacts(), when.parse().unwrap())?;
        assert_eq!(result.is_some(), sendable, "{when} archive={archive}");
        if let Some(sent) = result {
            assert_eq!(sent.event, "announcement.published");
            assert_eq!(sent.method, "email");
            assert_eq!(sent.destination, "office@example.test");
        }
    }
    Ok(())
}
