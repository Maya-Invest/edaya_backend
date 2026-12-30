use super::*;
use edaya_school::domain::assessments::{Mark, Sheet, profile};

const MARKS: &str = "FROM assessment_results WHERE assessment IN";

fn roster(students: usize, sheets: usize) -> Database {
    let db = marks_db();
    let policy = json!({"academicYearId":"y1","revision":2,"status":"completed",
        "scale":{"id":"scale","schoolId":"eden","name":"Letters","minScore":0,"maxScore":20,
        "decimalPlaces":2,"roundingMode":"nearest","revision":3,"intervalConvention":"continuous",
        "ranges":[{"id":"ok","letter":"A","minScore":0,"maxScore":20}]}});
    db.execute("UPDATE grade_levels SET doc=json_set(doc,'$.gradingPolicies',json_array(json(?))) WHERE id='g0'",[policy.to_string()]).unwrap();
    db.execute_batch(&format!("
        WITH RECURSIVE seq(i) AS (VALUES(2) UNION ALL SELECT i+1 FROM seq WHERE i<{students})
        INSERT INTO students(sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,doc)
            SELECT i,'','','','','',json_set(doc,'$.id',printf('peer%03d',i),'$.firstName',printf('Peer%03d',i))
            FROM seq,students WHERE id='s1';
        UPDATE assessment_events SET doc=json_set(doc,'$.marksStatus','submitted',
            '$.marksReview.rosterStudentIds',json((SELECT json_group_array(id) FROM students WHERE id='s1' OR id LIKE 'peer%')));
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<{sheets}-1)
        INSERT INTO assessment_events(doc)
            SELECT json_set(doc,'$.id',printf('quiz%03d',i)) FROM seq,assessment_events WHERE id='quiz';
        INSERT INTO assessment_results(doc)
            SELECT json_object('id',s.id||'-'||a.id,'assessmentId',a.id,'studentId',s.id,'score',14,
                'revision',1,'createdAt','2026-09-01T08:30:00.000Z')
            FROM students s,assessment_events a WHERE s.id='s1' OR s.id LIKE 'peer%';
    ")).unwrap();
    db
}

fn summary() -> Result<SchoolRequest> {
    teacher(
        "POST",
        "queries/get-teacher-subject-period-summary",
        json!({"classSubjectId":"literature-a","periodId":"p1"}),
    )
}
fn family(period: &str) -> Result<SchoolRequest> {
    let mut req = staff(
        "POST",
        "queries/get-guardian-period-results",
        json!({"studentId":"s1","periodId":period}),
    )?;
    req.actor = Some(ActorId::new("guardian-id")?);
    req.kind = Some(Kind::Guardian);
    req.year = Some(YearId::new("y1")?);
    Ok(req)
}

#[test]
fn report_inputs_grow_with_submitted_marks() -> Result<()> {
    // Before indexing, each request visited 128 / 8,192 / 524,288 ranking
    // inputs. Keep the same storage ceilings, with ~10% VM planner headroom.
    for (students, sheets, teacher_steps, family_steps) in [
        (8, 4, 990, 1340),
        (32, 16, 7400, 13500),
        (128, 64, 103000, 202000),
    ] {
        let db = roster(students, sheets);
        let marks = students * sheets;
        // Reference payload on this native target. Sheet ranking retains one
        // mark reference per input and one sheet roster at a time. Live family
        // ranking holds all roster references plus the existing average pairs.
        // Excludes keys, spare capacity, container headers and allocator overhead.
        let grouped = marks * size_of::<&Mark>() + students * size_of::<&StudentId>();
        let rosters = marks * size_of::<&StudentId>();
        let pairs = marks * size_of::<(&Sheet, &Mark)>();
        eprintln!(
            "{marks} marks: sheet grouping {grouped} bytes, live rosters {rosters} bytes + pairs {pairs} bytes"
        );
        for (name, req, expected, budget) in [
            (
                "teacher",
                summary()?,
                expected_teacher(students, sheets),
                Budget {
                    calls: 16,
                    targeted: 1,
                    rows: marks + students + sheets + 19,
                    steps: teacher_steps,
                },
            ),
            (
                "family",
                family("p1")?,
                expected_family(students, sheets),
                Budget {
                    calls: 21,
                    targeted: 2,
                    rows: 2 * marks + 2 * sheets + 19,
                    steps: family_steps,
                },
            ),
        ] {
            profile::take();
            let (response, cost) = measure(&db, req, MARKS);
            let (rank, join, sheet) = profile::take();
            assert_eq!(response?, expected);
            eprintln!(
                "{name} {students}x{sheets} rank inputs={rank} join inputs={join} sheet lookups={sheet}"
            );
            // One ranking pass. Both paths group marks and join them once.
            // Family may also visit the full sheet to find the selected child.
            assert_eq!(rank, marks);
            assert!(join <= 3 * marks, "{name}: {join} join inputs");
            assert!(sheet <= marks, "{name}: {sheet} sheet lookups");
            assert_eq!(cost.target_rows.get(), budget.targeted * marks);
            cost.check(name, marks as u32, budget);
        }
    }
    Ok(())
}

fn expected_teacher(students: usize, sheets: usize) -> Value {
    let contributions = quizzes(sheets).map(|id|json!({"assessmentId":id,"title":"Quiz","coefficient":1.0,
        "maxScore":20.0,"score":14.0,"designation":null,"grading":null,"rank":1,"participantCount":students
    })).collect::<Vec<_>>();
    let rows=(1..=students).map(|i|{
        let (id,first)=if i==1 {("s1".into(),"Ben".into())} else {(format!("peer{i:03}"),format!("Peer{i:03}"))};
        json!({"studentId":id,"firstName":first,"lastName":"Test","average":14.0,"grading":grade(),
            "contributions":contributions,"comment":null,"rank":1,"participantCount":students})
    }).collect::<Vec<_>>();
    json!({"classSubjectId":"literature-a","classGroupId":"a","periodId":"p1","calculationReady":true,
        "cohortComplete":true,"students":rows})
}
fn quizzes(sheets: usize) -> impl Iterator<Item = String> {
    (0..sheets).map(|i| {
        if i == 0 {
            "quiz".into()
        } else {
            format!("quiz{i:03}")
        }
    })
}
fn grade() -> Value {
    json!({"scaleId":"scale","scaleRevision":3,"policyRevision":2,"value":14.0,"reportedValue":14.0,
        "decimalPlaces":2,"roundingMode":"nearest","maximum":20.0,"mention":{"id":"ok","code":"A","label":"A"}})
}
fn expected_family(students: usize, sheets: usize) -> Value {
    let marks=quizzes(sheets).map(|id|json!({"id":format!("s1-{id}"),"assessmentId":id,
        "classSubjectId":"literature-a","subjectId":"literature","periodId":"p1","title":"Quiz","date":null,
        "score":14.0,"designation":null,"coefficient":1.0,"maxScore":20.0,"description":null,"kind":"quiz",
        "notes":null,"grading":null,"originalEntry":null,"rank":1,"participantCount":students})).collect::<Vec<_>>();
    json!({"studentId":"s1","periodId":"p1","academicYearId":"y1","classGroupId":"a","state":"provisional",
    "reportId":null,"publishedAt":null,"teacherComment":null,"principalComment":null,"calculationReady":true,
    "average":14.0,"grading":grade(),"marks":marks,"sections":[{
        "sectionId":"subject:literature","sectionKind":"subject","subjectId":"literature","coefficient":3.0,
        "order":0,"name":"Literature","grading":grade(),"average":14.0,"weight":3.0,
        "classSubjectId":"literature-a","participantCount":students,"rank":1,"subResults":[]
    }]})
}

#[test]
fn sheet_cohorts_and_period_standings_treat_unranked_marks_differently() -> Result<()> {
    let db = roster(8, 2);
    db.execute_batch("
        UPDATE assessment_events SET doc=json_set(doc,'$.marksReview.rosterStudentIds',
            json_array('s1','peer002','peer003','peer004','peer005','peer006','peer008'));
        UPDATE assessment_results SET doc=json_set(doc,'$.score',14.004) WHERE student='s1';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',13) WHERE student='peer003';
        UPDATE assessment_results SET doc=json_remove(doc,'$.score') WHERE student IN ('peer004','peer005','peer006');
        UPDATE assessment_results SET doc=json_set(doc,'$.designation','absent') WHERE student='peer005';
        UPDATE assessment_results SET doc=json_set(doc,'$.designation','exempt') WHERE student='peer006';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',19) WHERE student='peer007';
    ").unwrap();
    let mut prior = grade();
    prior["policyRevision"] = json!(1);
    db.execute("UPDATE assessment_results SET doc=json_set(doc,'$.calculation',json(?)) WHERE student='peer008'", [prior.to_string()]).unwrap();
    let results = measure(&db, summary()?, MARKS).0?;
    let students = results["students"].as_array().unwrap();
    let standing = |v: &Value| (v["rank"].as_u64(), v["participantCount"].as_u64());
    let ranked = |rank, population| (Some(rank), Some(population));
    let none = (None, None);
    let expected = [
        (ranked(1, 3), ranked(2, 4)),
        (ranked(1, 3), ranked(2, 4)),
        (ranked(3, 3), ranked(4, 4)),
        (none, none),
        (none, none),
        (none, none),
        (none, ranked(1, 4)),
        (ranked(1, 1), none),
    ];
    assert_eq!(students.len(), expected.len());
    for (student, (sheet, period)) in students.iter().zip(expected) {
        assert_eq!(standing(student), period);
        for mark in student["contributions"].as_array().unwrap() {
            assert_eq!(standing(mark), sheet);
        }
    }
    let result = measure(&db, family("p1")?, MARKS).0?;
    assert_eq!(standing(&result["sections"][0]), ranked(1, 3));
    assert_eq!(result["sections"][0]["average"], 14.0);
    assert_eq!(standing(&result["marks"][0]), ranked(1, 3));
    db.execute(
        "UPDATE grade_levels SET doc=json_set(doc,'$.gradingPolicies[0].revision',3) WHERE id='g0'",
        [],
    )
    .unwrap();
    db.execute("UPDATE assessment_results SET doc=json_set(doc,'$.calculation',json(?)) WHERE student='s1'", [grade().to_string()]).unwrap();
    let result = measure(&db, family("p1")?, MARKS).0?;
    assert_eq!(result["calculationReady"], false);
    assert!(result["average"].is_null());
    assert_eq!(standing(&result["sections"][0]), none);
    assert_eq!(standing(&result["marks"][0]), ranked(1, 1));
    Ok(())
}

#[test]
fn transfer_keeps_prior_marks_in_source_order_without_mixing_live_cohorts() -> Result<()> {
    let mut db = roster(8, 4);
    copy_class(&db, "parallel", "Parallel");
    db.execute_batch("
        INSERT INTO class_subjects(doc)
        SELECT json_set(doc,'$.id','literature-next','$.classGroupId','parallel') FROM class_subjects WHERE id='literature-a';
        INSERT INTO academic_periods(doc)
        SELECT json_set(doc,'$.id','p2','$.startDate','2027-01-01T00:00:00.000Z','$.endDate','2027-03-31T00:00:00.000Z') FROM academic_periods WHERE id='p1';
        INSERT INTO academic_periods(doc)
        SELECT json_set(doc,'$.id','annual','$.endDate','2027-08-31T00:00:00.000Z') FROM academic_periods WHERE id='p1';
        UPDATE assessment_events SET doc=json_set(doc,'$.classGroupId','parallel','$.classSubjectId','literature-next','$.periodId','p2')
            WHERE id IN ('quiz001','quiz003');
        UPDATE assessment_results SET doc=json_set(doc,'$.score',10) WHERE assessment IN ('quiz001','quiz003') AND student='s1';
        UPDATE assessment_results SET doc=json_set(doc,'$.id','aaa') WHERE id='s1-quiz002';
    ").unwrap();
    post(
        &mut db,
        "commands/transfer-student",
        json!({"enrollmentId":"e1","nextClassGroupId":"parallel",
        "nextEnrollmentId":"e2","effectiveAt":"2027-01-01T00:00:00Z","acknowledgeSubjectChanges":true}),
    )?;
    let report = json!({"id":"annual-draft","version":1,"sourceMarks":[],"pendingCorrectionIds":[],"sourceAssessments":[],
        "pendingAssessmentIds":[],"calculationStale":false,"gradeLevelId":"g0","academicYearId":"y1",
        "reportConfigurationRevision":0,"studentId":"s1","classGroupId":"parallel","periodId":"annual",
        "attendanceSummary":{"presentCount":0,"absenceCount":0,"excusedAbsenceCount":0,"lateCount":0,"total":0,"attendanceRate":0},
        "assessmentResultCount":0,"status":"draft","generatedAt":"2027-08-31T00:00:00.000Z","sectionResults":[],
        "aggregation":{"source":"assessments","sourcePeriodIds":["p2","p1"]}});
    db.execute(
        "INSERT INTO report_cards(doc) VALUES(?)",
        [report.to_string()],
    )
    .unwrap();
    let summary = measure(&db, summary()?, MARKS).0?;
    let teacher = &summary["students"][0]["contributions"];
    assert_eq!(teacher[0]["assessmentId"], "quiz002");
    assert_eq!(teacher[1]["assessmentId"], "quiz");
    let result = measure(&db, family("annual")?, MARKS).0?;
    assert_eq!(result["classGroupId"], "parallel");
    assert_eq!(result["sections"][0]["classSubjectId"], "literature-next");
    assert_eq!(result["average"], 12.0);
    assert!(result["sections"][0].get("rank").is_none());
    let marks = result["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 4);
    for (mark, (id, rank)) in
        marks
            .iter()
            .zip([("quiz001", 8), ("quiz003", 8), ("quiz", 1), ("quiz002", 1)])
    {
        assert_eq!(mark["assessmentId"], id);
        assert_eq!(mark["rank"], rank);
        assert_eq!(mark["participantCount"], 8);
    }
    Ok(())
}

#[test]
fn mark_order_and_sheet_order_remain_distinct_across_subjects() -> Result<()> {
    let db = roster(8, 4);
    db.execute_batch("
        INSERT INTO subjects(doc) SELECT json_set(doc,'$.id','art','$.name','Art') FROM subjects WHERE id='literature';
        INSERT INTO class_subjects(doc) SELECT json_set(doc,'$.id','art-a','$.subjectId','art') FROM class_subjects WHERE id='literature-a';
        UPDATE assessment_events SET doc=json_set(doc,'$.classSubjectId','art-a') WHERE id='quiz003';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',0.1) WHERE id='s1-quiz';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',0.2,'$.id','middle') WHERE id='s1-quiz001';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',0.3,'$.id','first') WHERE id='s1-quiz002';
    ").unwrap();
    // The same decimals sum to different IEEE-754 values in reverse order.
    let teacher = measure(&db, summary()?, MARKS).0?;
    assert_eq!(teacher["students"][0]["average"], 0.19999999999999998);
    profile::take();
    let family = measure(&db, family("p1")?, MARKS).0?;
    let (rank, join, sheet) = profile::take();
    let sections = &family["sections"];
    assert_eq!(sections[0]["subjectId"], "art");
    assert_eq!(sections[0]["rank"], 1);
    assert_eq!(sections[1]["subjectId"], "literature");
    assert_eq!(sections[1]["grading"]["value"], 0.20000000000000004);
    assert_eq!(sections[1]["rank"], 8);
    assert_eq!(sections[1]["participantCount"], 8);
    assert_eq!(rank, 32);
    assert!(join <= 96 && sheet <= 32);
    Ok(())
}
