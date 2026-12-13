use crate::domain::school_life::attendance::*;
use crate::domain::*;

fn class() -> Class {
    Class {
        name: "Class A".to_string(),
        id: ClassId::new("c").unwrap(),
        school_id: SchoolId::new("s").unwrap(),
        academic_year_id: YearId::new("ay").unwrap(),
        grade_level_id: GradeId::new("g").unwrap(),
        grade_order: 1,
        homeroom_staff_id: None,
        short_name: None,
        created_at: None,
        capacity: Some(3),
        attendance_mode: AttendanceMode::Daily,
    }
}
#[test]
fn capacity_and_enrollment_dates_are_enforced_without_storage() {
    let class = class();
    assert_eq!(class.check_capacity(2), Ok(()));
    for occupied in [3, 4] {
        assert!(matches!(
            class.check_capacity(occupied),
            Err(Error::Conflict("CLASS_GROUP_CAPACITY_EXCEEDED", _))
        ));
    }
    let now = "2026-09-01T00:00:00Z".parse::<Instant>().unwrap();
    let row = Enrollment::start(
        EnrollmentId::new("e").unwrap(),
        StudentId::new("student").unwrap(),
        &class,
        1,
        now,
        now,
    )
    .unwrap();
    let staff = ActorId::new("staff").unwrap();
    assert!(matches!(
        row.clone().close(
            now - chrono::Duration::days(1),
            staff.clone(),
            End::Transferred
        ),
        Err(Error::Invalid(_))
    ));
    let closed = row.close(now, staff, End::Withdrawn).unwrap();
    assert!(!closed.active());
    assert!(matches!(
        closed.ensure_active(),
        Err(Error::Conflict("ENROLLMENT_NOT_ACTIVE", _))
    ));
}

#[test]
fn draft_merges_changed_marks_and_freezes_full_roster_on_submission() {
    let class = class();
    let now = "2026-09-01T00:00:00Z".parse::<Instant>().unwrap();
    let profile = Profile {
        school_id: class.school_id.clone(),
        subject_id: SubjectId::new("owner").unwrap(),
        kind: Kind::Staff,
        actor_id: ActorId::new("staff").unwrap(),
        grants: vec![],
    };
    let a = StudentId::new("one").unwrap();
    let b = StudentId::new("two").unwrap();
    let roster = vec![a.clone(), b.clone()];
    let stamp = Occurrence::Daily {
        class_group_id: class.id.clone(),
        date: now.date_naive(),
    };
    let mut sheet = Sheet::fresh(&class, &stamp, now, now).unwrap();
    let mark = |student_id, status| Entry {
        student_id,
        status,
        notes: None,
        teacher_explanation: None,
    };
    let mut cmd = Submit {
        request_id: "one".into(),
        expected_version: 0,
        occurrence: stamp,
        entries: vec![mark(a.clone(), Mark::Absent)],
    };
    assert!(matches!(
        sheet.apply(Action::Submitted, &cmd, &profile, now, roster.clone()),
        Err(Error::Conflict("ATTENDANCE_INCOMPLETE", _))
    ));
    assert_eq!(sheet.version, 0);
    sheet
        .apply(Action::DraftSaved, &cmd, &profile, now, roster.clone())
        .unwrap();
    cmd.expected_version = 1;
    cmd.entries.push(mark(a.clone(), Mark::Late));
    assert!(matches!(
        sheet.apply(Action::Submitted, &cmd, &profile, now, roster.clone()),
        Err(Error::Conflict("DUPLICATE_ATTENDANCE", _))
    ));
    cmd.entries = vec![mark(a, Mark::Late), mark(b, Mark::Present)];
    sheet
        .apply(Action::Submitted, &cmd, &profile, now, roster.clone())
        .unwrap();
    assert!(sheet.submitted());
    assert_eq!(sheet.roster(vec![]), roster);
    assert_eq!(sheet.history.len(), 2);
    assert_eq!(sheet.history[0].payload.entries[0].status, Mark::Absent);
    assert_eq!(sheet.draft_entries[0].status, Mark::Late);
}
