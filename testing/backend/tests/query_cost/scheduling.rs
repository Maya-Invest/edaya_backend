use super::{Cost, Meter, school};
use edaya_school::{
    domain::{
        ClassId, LessonId, OfferingId, Result, SchoolId, StudentId, SubjectId, YearId,
        access::authorization::StudentScope,
    },
    ports::{
        access::AccountLinks,
        enrollment::Selections,
        finance::Finance,
        timetable::{Calendar, GenerationInputs, LessonScope},
    },
};
use edaya_sqlite::Store;

#[test]
fn scheduling_and_background_checks_skip_unrelated_history() -> Result<()> {
    let db = school();
    db.execute_batch(r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        CREATE TEMP TABLE archive AS
          WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<4096)
          SELECT 'old'||n AS id FROM seq;
        INSERT INTO lessons(doc) SELECT json_object('id',id,'classGroupId','b','classSubjectId','past',
          'startsAt','2025-12-01T10:00:00Z','endsAt','2025-12-01T11:00:00Z') FROM archive;
        INSERT INTO assessment_events SELECT doc FROM lessons;
        INSERT INTO lessons(doc) VALUES('{"id":"recent","classGroupId":"a","classSubjectId":"target",
          "startsAt":"2026-01-01T10:00:00Z","endsAt":"2026-01-01T11:00:00Z"}');
        INSERT INTO attendance_sheets SELECT json_object('id',id,'classGroupId','b','date','2025-12-01',
          'kind','lesson','lessonSessionId',id) FROM archive;
        INSERT INTO teacher_workflow_states SELECT json_object('workflow','marks','targetId',id) FROM archive;
        INSERT INTO teacher_corrections(doc,snapshot) SELECT json_object('id',id,'workflow','marks',
          'classGroupId','b','targetId',id,'createdAt','2025-12-01'),json_object('lessonSessionId',id) FROM archive;
        INSERT INTO fee_catalog VALUES('{"id":"fee","academicYearId":"y"}');
        INSERT INTO fee_accounts VALUES('{"id":"account","academicYearId":"y","studentId":"s001"}');
        INSERT INTO fee_payments SELECT json_object('id',id,'academicYearId','y','accountId','account') FROM archive;
        INSERT INTO fee_entries SELECT json_object('id',id,'accountId','account') FROM archive;
        INSERT INTO fee_runs SELECT json_object('id',id,'catalogServiceId','fee','status','completed') FROM archive;
    "#).unwrap();
    let cost = Cost::default();
    let store = Store::open(Meter(&db, &cost), &SchoolId::new("eden")?)?;
    cost.take("open");
    let start = "2026-02-01T00:00:00Z".parse().unwrap();
    let end = "2026-02-08T00:00:00Z".parse().unwrap();
    assert!(store.lessons_between(start, end)?.is_empty());
    let lessons = cost.take("lesson window").1;
    assert!(store.assessments_between(start, end)?.is_empty());
    let assessments = cost.take("assessment window").1;
    let offering = OfferingId::new("target")?;
    let scope = LessonScope {
        classes: vec![ClassId::new("a")?],
        subjects: vec![offering.clone()],
        lessons: vec![],
    };
    assert!(store.sessions(&scope, Some((start, end)))?.is_empty());
    let calendar = cost.take("calendar").1;
    let ids = [LessonId::new("absent")?, LessonId::new("old4096")?];
    assert_eq!(store.protected_sessions(&ids)?, ids[1..]);
    let protected = cost.take("lesson dependencies").1;
    assert!(!store.selection_dependencies(&offering, &StudentId::new("s001")?)?);
    let enrollment = cost.take("selection dependencies").1;
    assert!(store.next_run()?.is_none());
    let billing = cost.take("idle billing").1;
    assert!(!store.linked_account(&SubjectId::new("absent")?)?);
    let linked = cost.take("linked account").1;
    let scope = vec![(
        YearId::new("next")?,
        StudentScope {
            all: true,
            ids: vec![],
            classes: vec![],
        },
    )];
    let books = store.ledger(&scope)?;
    assert!(books.entries.is_empty() && books.payments.is_empty());
    let ledger = cost.take("ledger outside the archived year").1;
    assert!(ledger < 500, "ledger {ledger}");
    assert!(lessons < 300 && assessments < 300 && calendar < 500);
    assert!(protected < 600 && enrollment < 500 && billing < 150 && linked < 150);
    Ok(())
}

#[test]
fn late_incident_and_logbook_pages_seek_to_the_cursor() -> Result<()> {
    use edaya_school::{
        domain::{ActorId, school_life::logbook::PageQuery},
        ports::school_life::{Incidents, Logbook},
    };
    let db = school();
    db.execute_batch(r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<4096)
        INSERT INTO lessons(doc)
          SELECT json_object('id',printf('log%04d',n),'classGroupId','a','classSubjectId','math',
             'schoolId','eden','displayLabel','Lesson','startsAt',strftime('%Y-%m-%dT%H:%M:%fZ','2026-01-01','+'||n||' minutes')) FROM seq;
        INSERT INTO incidents(doc)
          SELECT json_object('id',id,'classGroupId','a','reporterId','teacher','date',doc->>'$.startsAt') FROM lessons;
    "#).unwrap();
    let id = SchoolId::new("eden")?;
    let cost = Cost::default();
    let store = Store::open(Meter(&db, &cost), &id)?;
    let q = PageQuery {
        class_group_id: ClassId::new("a")?,
        class_subject_id: OfferingId::new("math")?,
        view: "all".into(),
        cursor: None,
    };
    let cursor = "2026-01-01T00:02:00Z".parse().unwrap();
    cost.take("open");
    let items = store.summary_page(&id, &q, Some((cursor, LessonId::new("log0002")?)))?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id.as_str(), "log0001");
    let logs = cost.take("late logbook page").1;
    let start = "2026-01-01T00:01:00Z".parse().unwrap();
    let incidents = store.authored(
        &ActorId::new("teacher")?,
        &q.class_group_id,
        Some((start, "log0001".into())),
    )?;
    assert!(incidents.is_empty());
    let authored = cost.take("late incidents page").1;
    assert!(
        logs < 500 && authored < 250,
        "logbook {logs} incidents {authored}"
    );
    Ok(())
}
