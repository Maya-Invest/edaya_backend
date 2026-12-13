use edaya_platform::domain::{
    ActorId, Assurance, Channel, Error, FirstOperator, Notifications, PlatformAccess, Principal,
    Result, SchoolId, SchoolPolicy, SubjectId, SystemSettings,
};

#[test]
fn only_the_active_operator_can_delegate_platform_permissions() -> Result<()> {
    let initial: FirstOperator = serde_json::from_value(serde_json::json!({
        "subjectId":"operator", "email":"operator@example.test"
    }))
    .unwrap();
    let operator = initial.activate(
        ActorId::new("platform-actor")?,
        "2026-10-31T08:30:00Z".parse().unwrap(),
    )?;
    let mut principal = Principal {
        subject: SubjectId::new("different")?,
        assurance: Assurance::Strong,
        teacher_scope: None,
    };
    assert!(matches!(
        PlatformAccess::bind(&principal, operator.clone()),
        Err(Error::Unauthorized)
    ));
    principal.subject = operator.subject_id.clone();
    let mut inactive = operator.clone();
    inactive.is_active = false;
    assert!(matches!(
        PlatformAccess::bind(&principal, inactive),
        Err(Error::Unauthorized)
    ));
    let access = PlatformAccess::bind(&principal, operator)?;
    let target = ActorId::new("other-actor")?;
    access.delegate(&target, &["PLATFORM_USER_MANAGE".into()])?;
    assert_eq!(
        access.delegate(&target, &["PLATFORM_REGISTER_SCHOOL".into()]),
        Err(Error::Forbidden)
    );
    assert!(matches!(
        access.delegate(&access.operator().id, &[]),
        Err(Error::Conflict("PLATFORM_USER_SELF_EDIT", _))
    ));
    Ok(())
}

#[test]
fn school_preferences_are_limited_by_platform_policy() -> Result<()> {
    let mut system = SystemSettings::initial("2026-10-31T08:30:00Z".parse().unwrap());
    system.settings.notify_sms = Some(false);
    system.settings.notify_email = Some(true);
    system.settings.teacher_codes_enabled = false;
    let policy = SchoolPolicy {
        active: true,
        reason: String::new(),
        organization_id: None,
        teacher_codes: Some(true),
        automatic_invitations: None,
        spark: None,
        notifications: Some(Notifications {
            enabled: vec![Channel::Email, Channel::Sms],
            preferred: Some(Channel::Sms),
        }),
    };
    let effective = policy.effective(SchoolId::new("school")?, 7, &system);
    assert_eq!(
        (effective.revision, effective.system_revision),
        (7, system.revision)
    );
    assert!(!effective.teacher_codes);
    let notifications = effective.notifications.unwrap();
    assert_eq!(notifications.enabled, vec![Channel::Email]);
    assert_eq!(notifications.preferred, None);
    Ok(())
}
