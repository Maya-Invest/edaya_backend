use super::*;
use edaya_foundation::atomic;
use edaya_http::timetable_generation::{self, Snapshot};
use edaya_school::{
    domain::{
        academics::{catalog::PeriodDefinition, teaching::Program},
        access::authorization::Actor,
        school_life::CalendarEntry,
        timetable::{calendar::LessonSession, planning::Input},
    },
    ports::{
        people::Catalog,
        timetable::{GenerationInputs, TeachingResources},
    },
    services::timetable::scheduling::{Generation, prepare_generation},
};

fn now() -> Instant {
    "2026-09-01T08:30:00Z".parse().unwrap()
}

fn request_generation() -> Result<SchoolRequest> {
    let mut request = staff(
        "POST",
        "commands/generate-class-group-timetable",
        json!({"academicYearId":"y1","classGroupId":"a","startDate":"2027-03-01","endDate":"2027-03-08",
        "options":{"generationMode":"free"},
        "placementParameters":{"periodsPerWeekByClassSubjectId":{"literature-a":1}}}),
    )?;
    request.year = Some(YearId::new("y1")?);
    Ok(request)
}

fn prepare(db: &Database, request: SchoolRequest) -> Result<Snapshot> {
    atomic(db, |tx| {
        let store = Store::open(FixtureSql(tx), &request.school)?;
        timetable_generation::prepare(&store, request, now())
    })
}

// The fixture knows about its one resource reservation but has no mutation capabilities.
struct ReadOnly(Value);
impl Catalog for ReadOnly {
    fn school_info(&self) -> Result<School> {
        Ok(serde_json::from_value(self.0["school"].clone()).unwrap())
    }
    fn school_years(&self) -> Result<Vec<AcademicYear>> {
        Ok(serde_json::from_value(self.0["years"].clone()).unwrap())
    }
}
impl GenerationInputs for ReadOnly {
    fn planning_classes(&self) -> Result<Vec<Class>> {
        Ok(serde_json::from_value(self.0["classes"].clone()).unwrap())
    }
    fn planning_calendar(&self, _: &YearId) -> Result<(Vec<PeriodDefinition>, Vec<CalendarEntry>)> {
        Ok((
            serde_json::from_value(self.0["definitions"].clone()).unwrap(),
            vec![],
        ))
    }
    fn teaching_resources(&self, year: &YearId) -> Result<TeachingResources> {
        let mut program = Program {
            subjects: serde_json::from_value(self.0["subjects"].clone()).unwrap(),
            offerings: serde_json::from_value(self.0["classSubjects"].clone()).unwrap(),
        };
        program.subjects.retain(|s| s.academic_year_id == *year);
        program
            .offerings
            .retain(|o| program.subjects.iter().any(|s| s.id == o.subject_id));
        Ok(TeachingResources {
            program,
            teachers: serde_json::from_value(self.0["teachers"].clone()).unwrap(),
            assignments: serde_json::from_value(self.0["assignments"].clone()).unwrap(),
            absences: vec![],
        })
    }
    fn lessons_between(&self, start: Instant, end: Instant) -> Result<Vec<LessonSession>> {
        let mut lessons: Vec<LessonSession> =
            serde_json::from_value(self.0["lessons"].clone()).unwrap();
        lessons.retain(|l| l.starts_at < end && l.ends_at > start);
        Ok(lessons)
    }
    fn assessments_between(&self, _: Instant, _: Instant) -> Result<Vec<assessments::Sheet>> {
        Ok(vec![])
    }
    fn protected_sessions(&self, ids: &[LessonId]) -> Result<Vec<LessonId>> {
        Ok(ids
            .iter()
            .filter(|id| id.as_str() == "lab")
            .cloned()
            .collect())
    }
}

fn fixture() -> Value {
    serde_json::from_str::<Vec<Value>>(include_str!("../../../fixtures/schools.json"))
        .unwrap()
        .remove(0)
}

fn from_fixture(seed: Value) -> Result<Generation> {
    let request = request_generation()?;
    let actor = Actor::select(
        &request.principal,
        &request.school,
        serde_json::from_value(seed["profiles"][0].clone()).unwrap(),
        request.year,
        now(),
    )?;
    prepare_generation(
        &ReadOnly(seed),
        &actor,
        serde_json::from_value(request.body).unwrap(),
    )
}

fn reserve_room(tx: &Database, lesson: &str) {
    tx.execute("INSERT INTO school_resources(doc) VALUES(?)",
        [json!({"id":"room","schoolId":"eden","name":"Lab","kind":"location","createdAt":"2026-09-01T00:00:00Z"}).to_string()]).unwrap();
    tx.execute("INSERT INTO resource_allocations(doc) VALUES(?)",
        [json!({"id":"reservation","lessonSessionId":lesson,"resourceId":"room","createdAt":"2026-09-01T00:00:00Z"}).to_string()]).unwrap();
}

#[edaya_foundation::scenario]
fn read_only_generation_matches_sqlite_with_a_reserved_room_and_overlapping_year() -> Result<()> {
    let mut seed = fixture();
    seed["years"][1]["startDate"] = json!("2027-03-01T00:00:00Z");
    let mut period = seed["definitions"][0].clone();
    period["id"] = json!("pd2");
    period["order"] = json!(2);
    period["startTime"] = json!("09:00");
    period["endTime"] = json!("10:00");
    seed["definitions"].as_array_mut().unwrap().push(period);
    let mut lesson = seed["lessons"][0].clone();
    lesson["id"] = json!("lab");
    lesson["timetableGenerated"] = json!(true);
    lesson["startsAt"] = json!("2027-03-01T08:00:00Z");
    lesson["endsAt"] = json!("2027-03-01T09:00:00Z");
    // Only the other year's teaching assignment identifies the busy teacher.
    let mut subject = seed["subjects"][0].clone();
    subject["id"] = json!("literature-y2");
    subject["gradeLevelId"] = json!("g1");
    subject["academicYearId"] = json!("y2");
    seed["subjects"].as_array_mut().unwrap().push(subject);
    let mut offering = seed["classSubjects"][0].clone();
    offering["id"] = json!("literature-b");
    offering["subjectId"] = json!("literature-y2");
    offering["classGroupId"] = json!("b");
    seed["classSubjects"].as_array_mut().unwrap().push(offering);
    let mut assignment = seed["assignments"][1].clone();
    assignment["id"] = json!("lit-b");
    assignment["academicYearId"] = json!("y2");
    assignment["classSubjectId"] = json!("literature-b");
    seed["assignments"].as_array_mut().unwrap().push(assignment);
    let mut booking = lesson.clone();
    booking["timetableTeacherIds"] = json!([]);
    booking["timetableGenerated"] = json!(false);
    booking["id"] = json!("other-year");
    booking["classGroupId"] = json!("b");
    booking["classSubjectId"] = json!("literature-b");
    booking["startsAt"] = json!("2027-03-08T08:00:00Z");
    booking["endsAt"] = json!("2027-03-08T09:00:00Z");
    seed["lessons"] = json!([lesson, booking]);

    let db = Database::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let initial: InitialSchool = serde_json::from_value(seed.clone()).unwrap();
    atomic(&db, |tx| {
        initial.initialize(&FixtureSql(tx))?;
        reserve_room(tx, "lab");
        Ok(())
    })?;
    let actual = prepare(&db, request_generation()?)?;
    let generation = from_fixture(seed)?;
    let expected = edaya_application::timetable::snapshot(generation)?;
    assert_eq!(json!(actual), json!(expected));
    assert_eq!(actual.input.lessons.len(), 2);
    assert!(db.is_autocommit());
    let solve = |input: &Input| input.plan(now(), || "replacement".into());
    let schedule = solve(&actual.input)?;
    assert_eq!(json!(schedule), json!(solve(&expected.input)?));
    let sessions = &schedule.class_groups[0].sessions;
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0].starts_at,
        "2027-03-08T09:00:00Z".parse::<Instant>().unwrap()
    );
    edaya_foundation::observe(json!(schedule));
    Ok(())
}

#[edaya_foundation::scenario]
fn applying_a_valid_plan_only_needs_lesson_replacement() -> Result<()> {
    use edaya_school::ports::timetable::LessonReplacement;
    use std::cell::RefCell;

    struct Lessons(RefCell<Vec<LessonSession>>);
    impl LessonReplacement for Lessons {
        fn replace_generated(&self, ids: &[LessonId], rows: &[&LessonSession]) -> Result<()> {
            let mut saved = self.0.borrow_mut();
            saved.retain(|row| !ids.contains(&row.id));
            saved.extend(rows.iter().copied().cloned());
            Ok(())
        }
    }

    let mut seed = fixture();
    let old = &mut seed["lessons"][0];
    old["startsAt"] = json!("2027-03-01T08:00:00Z");
    old["endsAt"] = json!("2027-03-01T09:00:00Z");
    old["timetableGenerated"] = json!(true);
    let saved = Lessons(RefCell::new(
        serde_json::from_value(seed["lessons"].clone()).unwrap(),
    ));
    let generation = from_fixture(seed)?;
    let mut ids = ["new-1", "new-2"].into_iter();
    let mut plan = generation
        .input
        .plan(now(), || ids.next().unwrap().into())?;
    let rows = &mut plan.class_groups[0].sessions;
    rows[1].is_exception = true;
    assert_eq!(
        generation.apply(&saved, [rows.as_slice()]),
        Err(Error::Storage)
    );
    assert_eq!(saved.0.borrow()[0].id.as_str(), "lesson-1");
    rows[1].is_exception = false;
    generation.apply(&saved, [rows.as_slice()])?;
    assert_eq!(json!(*saved.0.borrow()), json!(rows));
    Ok(())
}

struct Plan {
    revision: Vec<u8>,
    sessions: Vec<Vec<LessonSession>>,
}

impl Plan {
    fn solve(db: &Database, prefix: &str) -> Result<Self> {
        let snapshot = prepare(db, request_generation()?)?;
        assert!(db.is_autocommit());
        let mut n = 0;
        let result = snapshot.input.plan(now(), || {
            n += 1;
            format!("{prefix}-{n}")
        })?;
        Ok(Self {
            revision: snapshot.revision,
            sessions: result
                .class_groups
                .into_iter()
                .map(|group| group.sessions)
                .collect(),
        })
    }
    fn commit(&self, db: &Database, request: SchoolRequest) -> Result<()> {
        atomic(db, |tx| {
            let store = Store::open(FixtureSql(tx), &request.school)?;
            timetable_generation::commit(&store, request, now(), &self.revision, &self.sessions)
        })
    }
}

fn existing_schedule() -> Result<Database> {
    let db = school();
    Plan::solve(&db, "original")?.commit(&db, request_generation()?)?;
    Ok(db)
}

fn lessons(db: &Database) -> Result<Vec<LessonSession>> {
    Store::open(FixtureSql(db), &SchoolId::new("eden")?)?.lessons_between(
        "2027-03-01T00:00:00Z".parse().unwrap(),
        "2027-03-09T00:00:00Z".parse().unwrap(),
    )
}

#[edaya_foundation::scenario]
fn room_booked_after_solving_blocks_replacement_before_deleting_any_lesson() -> Result<()> {
    let db = existing_schedule()?;
    let before = lessons(&db)?;
    let plan = Plan::solve(&db, "new")?;
    atomic(&db, |tx| {
        reserve_room(tx, "original-1");
        tx.execute_batch(r#"
            CREATE TRIGGER reject_delete BEFORE DELETE ON lessons BEGIN SELECT RAISE(ABORT,'stale plan reached replacement'); END;
        "#).unwrap();
        Ok(())
    })?;
    let result = plan.commit(&db, request_generation()?);
    let (status, body) = edaya_http::response(result.map(|()| Value::Null));
    assert_eq!(status, 409);
    assert_eq!(body["code"], "TIMETABLE_INPUT_CHANGED");
    assert_eq!(json!(lessons(&db)?), json!(before));
    edaya_foundation::observe(json!([status, body["code"]]));
    Ok(())
}

#[edaya_foundation::scenario]
fn revoking_the_timetable_grant_after_solving_blocks_the_same_staff_member() -> Result<()> {
    let db = existing_schedule()?;
    let before = lessons(&db)?;
    // The fixture owner normally receives all Grants independently of the Staff profile.
    atomic(&db, |tx| {
        tx.execute_batch("UPDATE school SET doc=json_remove(doc,'$.ownerSubjectId')")
            .unwrap();
        Ok(())
    })?;
    let plan = Plan::solve(&db, "new")?;
    atomic(&db, |tx| {
        tx.execute_batch(
            "UPDATE profiles SET doc=json_remove(doc,(
            SELECT fullkey FROM json_each(doc,'$.grants')
            WHERE value->>'$.permission'='TIMETABLE_MANAGE'
        )) WHERE actor='staff-id'",
        )
        .unwrap();
        Ok(())
    })?;
    assert_eq!(
        plan.commit(&db, request_generation()?),
        Err(Error::Forbidden)
    );
    assert_eq!(json!(lessons(&db)?), json!(before));
    Ok(())
}

#[edaya_foundation::scenario]
fn a_suspended_school_policy_after_solving_blocks_replacement() -> Result<()> {
    let db = existing_schedule()?;
    let before = lessons(&db)?;
    let plan = Plan::solve(&db, "new")?;
    let mut suspended = request_generation()?;
    suspended.policy.as_mut().unwrap().active = false;
    assert_eq!(plan.commit(&db, suspended), Err(Error::Suspended));
    assert_eq!(json!(lessons(&db)?), json!(before));
    Ok(())
}

#[edaya_foundation::scenario]
fn notification_failure_after_lesson_replacement_rolls_back_both_changes() -> Result<()> {
    use edaya_school::ports::notifications::Notifications;
    let db = existing_schedule()?;
    let before = lessons(&db)?;
    let plan = Plan::solve(&db, "new")?;
    atomic(&db, |tx| {
        tx.execute_batch("
            INSERT INTO reminder_changes(event,resource) VALUES('calendar.event_reminder','deleted-event');
            CREATE TRIGGER reject_completion BEFORE DELETE ON reminder_changes
            WHEN (SELECT count(*) FROM lessons WHERE id IN ('new-1','new-2')) = 2
            BEGIN SELECT RAISE(ABORT,'late reminder failure'); END;
        ").unwrap();
        Ok(())
    })?;
    let pending = || Store::open(FixtureSql(&db), &SchoolId::new("eden")?)?.pending_notices();
    let queued = pending()?;
    assert_eq!(queued.len(), 1);
    assert_eq!(plan.commit(&db, request_generation()?), Err(Error::Storage));
    assert_eq!(json!(lessons(&db)?), json!(before));
    assert_eq!(pending()?, queued);
    db.execute_batch("DROP TRIGGER reject_completion").unwrap();
    plan.commit(&db, request_generation()?)?;
    assert_eq!(json!(lessons(&db)?), json!(plan.sessions[0]));
    assert!(pending()?.is_empty());
    Ok(())
}
