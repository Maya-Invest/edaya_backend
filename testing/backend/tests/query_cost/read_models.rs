use super::{Cost, Meter, school};
use edaya_school::{
    domain::{
        ActorId, ClassId, Kind, Profile, Result, SchoolId, StudentId, SubjectId, YearId,
        access::authorization::StudentScope,
        read_models::{
            dashboard::Request,
            directory::{Direction, Query, Sort},
        },
    },
    ports::read_models::{Access, Dashboard, Directory, Home, Visibility, Window},
};
use edaya_sqlite::Store;

fn all() -> StudentScope {
    StudentScope {
        all: true,
        ids: vec![],
        classes: vec![],
    }
}

#[test]
fn dashboard_and_family_home_skip_unrelated_history() -> Result<()> {
    let db = school();
    db.execute_batch(include_str!("history.sql")).unwrap();
    let cost = Cost::default();
    let profile = Profile {
        school_id: SchoolId::new("eden")?,
        subject_id: SubjectId::new("owner")?,
        actor_id: ActorId::new("parent")?,
        kind: Kind::Guardian,
        grants: vec![],
    };
    let repo = Store::open(Meter(&db, &cost), &profile.school_id)?;
    let range = Window {
        year: YearId::new("y")?,
        student: StudentId::new("s001")?,
        start: "2026-01-06T00:00:00Z".parse().unwrap(),
        end: "2026-01-07T00:00:00Z".parse().unwrap(),
        now: "2026-01-06T08:00:00Z".parse().unwrap(),
        today: "2026-01-06T08:00:00Z".parse().unwrap(),
    };
    cost.take("open");
    let snapshot = repo.snapshot(
        &Request {
            school_id: profile.school_id.clone(),
            academic_year_id: range.year.clone(),
            academic_period_id: Some("term".into()),
            reference_date: None,
        },
        range.now,
        Access {
            students: all(),
            attendance: all(),
            enrollment: all(),
            classes: vec![ClassId::new("a")?, ClassId::new("b")?],
            staff: true,
            reports: true,
            finance: true,
            discipline: true,
            assessments: true,
            grades: true,
            calendar: true,
            photos: true,
        },
    )?;
    let totals = snapshot.totals;
    assert_eq!(
        (totals.students, totals.discipline, totals.metrics.incidents),
        (300, 1, 1)
    );
    assert_eq!(
        (totals.overdue_amount, totals.paid, totals.published),
        (40, 12, 0)
    );
    assert_eq!(snapshot.events[0].id, "event");
    let dashboard = cost.take("school overview").1;
    let cards = repo
        .highlights(&profile, &range, Some(&ClassId::new("a")?))?
        .cards;
    assert_eq!(
        (cards.balance, cards.overdue, cards.reports, cards.unread),
        (40, 1, 0, 1)
    );
    assert_eq!(
        (cards.documents, cards.marks, cards.surveys),
        (1, Some(1), 1)
    );
    assert_eq!(cards.photo.as_deref(), Some("pending"));
    let highlights = cost.take("guardian highlights").1;
    let events = repo.timetable(&range)?;
    assert_eq!(
        events.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(),
        ["lesson", "linked", "timed"]
    );
    let timetable = cost.take("guardian timetable").1;
    assert!(dashboard < 30_000, "overview {dashboard}");
    assert!(highlights < 2500, "highlights {highlights}");
    assert!(timetable < 2500, "timetable {timetable}");
    Ok(())
}

#[test]
fn roster_and_directory_fetch_only_the_requested_students() -> Result<()> {
    let db = school();
    db.execute_batch(r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        INSERT INTO classes(label_key,id_key,doc) VALUES ('C','c','{"id":"c","academicYearId":"y","name":"C"}');
        UPDATE enrollments SET doc=json_set(doc,'$.classGroupId','c') WHERE student='s001';
        INSERT INTO academic_periods(doc) VALUES('{"id":"term","academicYearId":"y"}');
        INSERT INTO dashboard_grading SELECT id,'term',class,student,1 FROM enrollments;
        INSERT INTO grade_scores SELECT assessment,student,12,20,1 FROM dashboard_grading;
        INSERT INTO attendance_sheets(doc) VALUES('{"id":"day","classGroupId":"a","date":"2026-01-06","kind":"daily"}');
        INSERT INTO attendance_marks(doc)
          SELECT json_object('id',id,'studentId',student,'sheetId','day','status','late')
          FROM enrollments WHERE class='a';
    "#).unwrap();
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &SchoolId::new("eden")?)?;
    let access = visibility()?;
    cost.take("open");
    let roster = Query {
        view: Some("class-roster".into()),
        class_group_id: Some(ClassId::new("c")?),
        ..Default::default()
    };
    assert_eq!(
        repo.class_members(&roster, &access)?,
        [StudentId::new("s001")?]
    );
    let members = cost.take("class member IDs").1;
    let class = repo.student_page(&roster, &access)?;
    assert_eq!(class.total, 1);
    assert_eq!(class.rows[0].class_id.as_ref().unwrap().as_str(), "c");
    let class_page = cost.take("class roster").1;
    let q = Query {
        sort: Sort::Name,
        offset: Some(280),
        limit: Some(10),
        ..Default::default()
    };
    let page = repo.student_page(&q, &access)?;
    assert_eq!(page.total, 300);
    assert_eq!(page.rows.len(), 10);
    assert_eq!(page.rows[0].id.as_str(), "s281");
    assert_eq!(page.rows[1].average, Some(12.0));
    assert_eq!(page.rows[1].attendance, Some(100.0));
    let names = cost.take("directory page by name").1;
    assert!(members < 1000, "class IDs {members}");
    assert!(class_page < 2500, "roster {class_page}");
    assert!(names < 18_000, "directory {names}");
    Ok(())
}

#[test]
fn derived_orders_rank_the_entire_scope_before_pagination() -> Result<()> {
    let db = school();
    db.execute_batch(r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        INSERT INTO academic_periods(doc) VALUES('{"id":"term","academicYearId":"y"}');
        INSERT INTO dashboard_grading VALUES('exam','term','a','s300',1);
        INSERT INTO grade_scores VALUES('exam','s300',19,20,1);
        INSERT INTO attendance_sheets(doc) VALUES('{"id":"day","classGroupId":"a","date":"2026-01-06","kind":"daily"}');
        INSERT INTO attendance_marks(doc) VALUES('{"id":"mark","studentId":"s298","sheetId":"day","status":"present"}');
    "#).unwrap();
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &SchoolId::new("eden")?)?;
    let access = visibility()?;
    for (sort, first, second) in [
        (Sort::Average, "s300", "s001"),
        (Sort::Attendance, "s298", "s001"),
        (Sort::Class, "s001", "s003"),
    ] {
        let mut q = Query {
            sort,
            sort_dir: Direction::Desc,
            limit: Some(1),
            ..Default::default()
        };
        for (offset, expected) in [(0, first), (1, second)] {
            q.offset = Some(offset);
            let page = repo.student_page(&q, &access)?;
            assert_eq!(page.total, 300);
            assert_eq!(page.rows.len(), 1);
            assert_eq!(
                page.rows[0].id.as_str(),
                expected,
                "{:?} offset {offset}",
                q.sort
            );
        }
    }
    Ok(())
}

fn visibility() -> Result<Visibility> {
    let year = YearId::new("y")?;
    Ok(Visibility {
        students: all(),
        guardians: all(),
        classes: vec![],
        year: year.clone(),
        attendance: vec![(year.clone(), all())],
        enrollments: vec![(year.clone(), all())],
        grades: vec![(year, all())],
    })
}

#[test]
fn directory_keeps_scoped_order_without_scanning_grades_per_student() -> Result<()> {
    let db = school();
    db.execute_batch(r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        UPDATE students SET doc=json_set(doc,'$.status','inactive');
        INSERT INTO academic_periods(doc) VALUES('{"id":"p","academicYearId":"y"}');
        WITH tests(id) AS (VALUES('a'),('b'),('c'),('d'),('e'),('f'))
        INSERT INTO dashboard_grading SELECT t.id,'p',e.class,e.student,1 FROM tests t CROSS JOIN enrollments e;
        INSERT INTO grade_scores SELECT assessment,student,15,20,1 FROM dashboard_grading;
        INSERT INTO enrollments(doc) VALUES
            ('{"id":"old","studentId":"s300","academicYearId":"y","classGroupId":"b","enrollmentIndex":1,"status":"closed"}');
    "#).unwrap();
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &SchoolId::new("eden")?)?;
    let mut args = Query {
        status: Some("inactive".into()),
        limit: Some(30),
        ..Default::default()
    };
    let mut access = visibility()?;
    cost.take("open");
    let page = repo.student_page(&args, &access)?;
    let steps = cost.take("directory by surname").1;
    assert_eq!(page.total, 300);
    assert_eq!(page.rows.len(), 30);
    assert_eq!(
        page.rows[0].enrollment_id.as_ref().unwrap().as_str(),
        "es300"
    );
    assert_eq!(page.rows[0].average, Some(15.0));
    assert_eq!(page.rows[29].id.as_str(), "s271");
    assert!(steps < 200_000, "directory used {steps} VM steps");

    access.students = StudentScope {
        all: false,
        ids: vec![],
        classes: vec![ClassId::new("a")?],
    };
    access.enrollments[0].1 = StudentScope {
        all: false,
        ids: vec![],
        classes: vec![ClassId::new("b")?],
    };
    let restricted = repo.student_page(&args, &access)?;
    assert_eq!(restricted.total, 150);
    assert_eq!(
        restricted.rows[0].enrollment_id.as_ref().unwrap().as_str(),
        "old"
    );
    assert_eq!(restricted.rows[1].id.as_str(), "s298");
    assert!(restricted.rows[1].enrollment_id.is_none());
    args.offset = Some(150);
    let empty = repo.student_page(&args, &access)?;
    assert_eq!(empty.total, 150);
    assert!(empty.rows.is_empty());
    Ok(())
}

#[test]
fn profile_links_seek_the_requested_guardians() -> Result<()> {
    use edaya_school::ports::read_models::{
        Collection, Condition, ProfileReads, Query as RecordQuery, Reader, Records, Selection,
    };
    let db = school();
    db.execute_batch(
        r#"
        INSERT INTO school(slot,doc) VALUES(1,'{"id":"eden"}');
        INSERT INTO guardians(doc)
            SELECT json_object('id','g'||id,'schoolId','eden','firstName','First','lastName',id,
                'createdAt','2026-01-01T00:00:00Z') FROM students;
        INSERT INTO guardian_links(doc)
            SELECT json_object('id','link-'||id,'guardianId','g'||id,'studentId',id) FROM students;
    "#,
    )
    .unwrap();
    let cost = Cost::default();
    let repo = Store::open(Meter(&db, &cost), &SchoolId::new("eden")?)?;
    cost.take("open");
    let result = repo.records(
        Collection::Links,
        Selection {
            guardian: None,
            scope: all(),
            enrollment_scopes: vec![],
        },
        RecordQuery {
            filter: Condition::In("guardianId", vec!["gs001".into(), "gs300".into()]),
            order: vec![],
            offset: 0,
            limit: 50,
            count: true,
        },
    )?;
    assert!(matches!(result, Records::Count(2)));
    let steps = cost.take("guardian links").1;
    let scope = Selection {
        guardian: None,
        scope: all(),
        enrollment_scopes: vec![],
    };
    let mut q = edaya_school::domain::read_models::directory::Guardians {
        limit: Some(10),
        offset: Some(290),
        ..Default::default()
    };
    let (total, rows) = repo.guardian_page(&q, &scope, None)?;
    assert_eq!((total, rows.len()), (300, 10));
    assert_eq!(rows[0].id.as_str(), "gs291");
    let (reads, _) = cost.take("guardian directory");
    q.offset = Some(300);
    let (total, rows) = repo.guardian_page(&q, &scope, None)?;
    assert_eq!((total, rows.len()), (300, 0));
    assert!(steps < 500, "guardian link lookup {steps}");
    assert_eq!(reads, 1);
    Ok(())
}
