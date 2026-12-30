use super::*;

const MARKS: &str = "FROM assessment_results WHERE assessment IN";

fn list() -> Result<SchoolRequest> {
    teacher(
        "POST",
        "queries/get-teacher-evaluation-list",
        json!({"academicYearId":"y1","classSubjectId":"literature-a","periodId":"p1"}),
    )
}

fn quiz_ids(n: u32) -> Vec<String> {
    let mut ids = vec!["quiz".to_owned()];
    ids.extend((1..n).map(|i| format!("quiz{i}")));
    ids.sort();
    ids
}

fn draft(id: &str) -> Value {
    json!({
        "id":id,"classGroupId":"a","classSubjectId":"literature-a","periodId":"p1","lessonSessionId":"lesson-1",
        "title":"Quiz","kind":"quiz","maxScore":20.0,"coefficient":1.0,"attachments":[],
        "createdAt":"2026-09-01T08:30:00.000Z","marksStatus":"draft","marksRevision":0,
        "marksReview":{"rosterStudentIds":[],"markEditorSubjectIds":{},"editedBySubjectIds":[],"history":[]}
    })
}

fn expected_editor(sheets: Vec<Value>, groups: Vec<Value>) -> Value {
    json!({
        "assessmentsRaw":sheets,"classSize":1,
        "classSubjectsRaw":[{"id":"literature-a","classGroupId":"a","subjectId":"literature","isOffered":true,
            "participationRevision":1,"completedPercentage":0.0,"chapterCount":0,"ongoingChapterCount":0,
            "completedChapterCount":0,"coefficient":3.0,"createdAt":"2025-09-01T00:00:00.000Z"}],
        "subjectsRaw":[{"academicYearId":"y1","categoryId":"languages","coefficient":3.0,"color":"mint",
            "createdAt":"2025-09-01T00:00:00.000Z","gradeLevelId":"g0","id":"literature","isOptional":true,
            "name":"Literature","reportOrder":0,"schoolId":"eden","shortName":"Lit"}],
        "markResults":groups
    })
}

#[test]
fn empty_list_uses_the_selected_program_once_and_skips_marks() -> Result<()> {
    let db = marks_db();
    db.execute(
        "UPDATE assessment_events SET doc=json_set(doc,'$.periodId','other')",
        [],
    )
    .unwrap();
    let expected =
        json!({"assessments":[],"classGroupId":"a","subjectName":"Literature","totalStudents":0});
    for (target, calls) in [("FROM subjects WHERE year", 1), (MARKS, 0)] {
        let (response, cost) = measure(&db, list()?, target);
        assert_eq!(response?, expected);
        assert_eq!(cost.targeted.get(), calls, "{target}");
    }
    Ok(())
}

#[test]
fn teacher_evaluation_list() -> Result<()> {
    let mut db = marks_db();
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )?;
    let mut previous = 1;
    for (n, calls, targeted, rows, steps) in [
        (1, 15, 1, 21, 350),
        (10, 15, 1, 39, 650),
        (50, 15, 1, 119, 1970),
        (100, 15, 1, 219, 3620),
        (101, 16, 2, 221, 3680),
    ] {
        for i in previous..n {
            db.execute(
                "INSERT INTO assessment_events(doc)
                SELECT json_set(doc,'$.id','quiz'||?1) FROM assessment_events WHERE id='quiz'",
                [i],
            )
            .unwrap();
            db.execute(
                "INSERT INTO assessment_results(doc)
                SELECT json_set(doc,'$.id','first'||?1,'$.assessmentId','quiz'||?1)
                FROM assessment_results WHERE id='first'",
                [i],
            )
            .unwrap();
        }
        previous = n;
        let (response, cost) = measure(&db, list()?, MARKS);
        let sheets: Vec<_> = quiz_ids(n).into_iter().map(|id|json!({
            "coefficient":1.0,"gradedCount":1,"id":id,"kind":"quiz","maxScore":20.0,"title":"Quiz"
        })).collect();
        assert_eq!(
            response?,
            json!({
                "assessments":sheets,"classGroupId":"a","subjectName":"Literature","totalStudents":1
            })
        );
        cost.check(
            "get-teacher-evaluation-list",
            n,
            Budget {
                calls,
                targeted,
                rows,
                steps,
            },
        );
    }
    let req = teacher(
        "POST",
        "queries/get-assessment-editor-context",
        json!({"classGroupId":"a","periodId":"p1"}),
    )?;
    let (response, cost) = measure(&db, req, MARKS);
    let mut sheets = vec![];
    let mut groups = vec![];
    for id in quiz_ids(101) {
        let mut sheet = draft(&id);
        sheet["marksRevision"] = json!(1);
        // The cloned sheets retain the original review metadata.
        sheet["marksReview"]["markEditorSubjectIds"] = json!({"first":"t-account"});
        sheet["marksReview"]["editedBySubjectIds"] = json!(["t-account"]);
        sheets.push(sheet);
        groups.push(json!({"assessmentId":id,"rosterCount":1,"results":[{
            "id":id.replace("quiz","first"),"assessmentId":id,"studentId":"s1",
            "createdAt":"2026-09-01T08:30:00.000Z","revision":0,"score":14.0,"designation":"scored",
            "originalEntry":{"kind":"numeric","maximum":20.0,"value":14.0}
        }]}));
    }
    assert_eq!(response?, expected_editor(sheets, groups));
    // Drafts still resolve the lesson and dated roster per sheet.
    cost.check(
        "get-assessment-editor-context",
        101,
        Budget {
            calls: 217,
            targeted: 2,
            rows: 420,
            steps: 16_000,
        },
    );
    Ok(())
}

#[test]
fn full_batch_counts_all_marks_for_501_students() -> Result<()> {
    let mut db = marks_db();
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )?;
    db.execute_batch("
        UPDATE classes SET doc=json_set(doc,'$.capacity',501) WHERE id='a';
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<500)
        INSERT INTO students(sort_key,name_key,reverse_key,identifier_key,compact_key,global_key,doc)
            SELECT i,'','','','','',json_set(doc,'$.id','extra'||i) FROM seq, students WHERE id='s1';
        INSERT INTO enrollments(doc)
            SELECT json_set(e.doc,'$.id','e'||s.id,'$.studentId',s.id)
            FROM students s, enrollments e WHERE e.id='e1' AND s.id LIKE 'extra%';
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<99)
        INSERT INTO assessment_events(doc)
            SELECT json_set(doc,'$.id',printf('quiz%02d',i)) FROM seq,assessment_events WHERE id='quiz';
        INSERT INTO assessment_results(doc)
            SELECT json_set(m.doc,'$.id',a.id||'-'||e.student,'$.studentId',e.student,'$.assessmentId',a.id)
            FROM assessment_results m,assessment_events a,enrollments e
            WHERE m.id='first' AND NOT (a.id='quiz' AND e.student='s1');
    ").unwrap();
    let (response, cost) = measure(&db, list()?, MARKS);
    let sheets = (0..100).map(|i| {
        let id = if i == 0 { "quiz".to_owned() } else { format!("quiz{i:02}") };
        json!({"coefficient":1.0,"gradedCount":501,"id":id,"kind":"quiz","maxScore":20.0,"title":"Quiz"})
    }).collect::<Vec<_>>();
    assert_eq!(
        response?,
        json!({
            "assessments":sheets,"classGroupId":"a","subjectName":"Literature","totalStudents":501
        })
    );
    assert_eq!(cost.target_rows.get(), 50_100);
    // All marks here belong to the one batch. Report UTF-8 payload separately
    // from request cost. Allocations for parsing and the editor response vary.
    let bytes: i64 = db
        .query_row(
            "SELECT sum(length(CAST(doc AS BLOB))) FROM assessment_results",
            [],
            |row| row.get(0),
        )
        .unwrap();
    eprintln!("100 sheets × 501 students, {bytes} bytes of stored mark JSON");
    cost.check(
        "get-teacher-evaluation-list-large-roster",
        100,
        Budget {
            calls: 15,
            targeted: 1,
            rows: 50_219,
            steps: 611_000,
        },
    );
    Ok(())
}

#[test]
fn editor_batches_readable_sheets_and_preserves_rosters_and_mark_order() -> Result<()> {
    let db = marks_db();
    db.execute_batch("
        INSERT INTO assessment_events(doc)
        SELECT json_set(doc,'$.id',value) FROM assessment_events,json_each('[\"blank\",\"second\",\"hidden\",\"later\"]')
        WHERE assessment_events.id='quiz';
        UPDATE assessment_events SET doc=json_set(doc,'$.periodId','other') WHERE id='later';
        UPDATE assessment_events SET doc=json_set(doc,'$.classSubjectId','removed') WHERE id='hidden';
    ").unwrap();
    let mark = |id: &str, sheet: &str, student: &str| {
        json!({
            "id":id, "assessmentId":sheet, "studentId":student, "revision":1, "createdAt":"2026-09-01T08:30:00.000Z"
        })
    };
    let mut scored = mark("d", "quiz", "s1");
    scored["score"] = json!(0.0);
    let mut absent = mark("b", "quiz", "s2");
    absent["designation"] = json!("absent");
    let incomplete = mark("c", "quiz", "s3");
    let mut exempt = mark("a", "second", "s1");
    exempt["designation"] = json!("exempt");
    for row in [
        &scored,
        &absent,
        &incomplete,
        &exempt,
        &mark("h", "hidden", "s1"),
        &mark("l", "later", "s1"),
    ] {
        db.execute(
            "INSERT INTO assessment_results(doc) VALUES(?)",
            [row.to_string()],
        )
        .unwrap();
    }
    let summary = |id: &str, count: usize| {
        json!({
            "coefficient":1.0,"gradedCount":count,"id":id,"kind":"quiz","maxScore":20.0,"title":"Quiz"
        })
    };
    let (response, cost) = measure(&db, list()?, MARKS);
    assert_eq!(
        response?,
        json!({
            "assessments":[summary("blank",0),summary("quiz",2),summary("second",1)],
            "classGroupId":"a","subjectName":"Literature","totalStudents":1
        })
    );
    assert_eq!(cost.target_rows.get(), 4);

    let mut expected = expected_editor(
        vec![draft("blank"), draft("quiz"), draft("second")],
        vec![
            json!({"assessmentId":"blank","rosterCount":1,"results":[]}),
            json!({"assessmentId":"quiz","rosterCount":3,"results":[absent,incomplete,scored]}),
            json!({"assessmentId":"second","rosterCount":1,"results":[exempt]}),
        ],
    );
    let editor = "queries/get-assessment-editor-context";
    let input = json!({"classGroupId":"a","periodId":"p1"});
    let teacher_editor = || teacher("POST", editor, input.clone());
    let (response, cost) = measure(&db, teacher_editor()?, MARKS);
    assert_eq!(response?, expected);
    assert_eq!(cost.target_rows.get(), 4);

    db.execute("DELETE FROM teacher_assignments WHERE id='lit-a'", [])
        .unwrap();
    let (denied, denied_cost) = measure(&db, list()?, MARKS);
    assert_eq!(denied, Err(Error::Forbidden));
    assert_eq!(denied_cost.targeted.get(), 0);
    let (homeroom, homeroom_cost) = measure(&db, teacher_editor()?, MARKS);
    assert_eq!(homeroom?, expected);
    assert_eq!(homeroom_cost.target_rows.get(), 4);
    db.execute("DELETE FROM teacher_assignments WHERE id='home-a'", [])
        .unwrap();
    let (denied, denied_cost) = measure(&db, teacher_editor()?, MARKS);
    assert_eq!(denied, Err(Error::Forbidden));
    assert_eq!(denied_cost.targeted.get(), 0);

    let grants = json!([
        {"permission":"GRADE_MANAGE","source":"manual","scopes":[{"kind":"school"}]},
        {"permission":"GRADE_READ","source":"manual","scopes":[
            {"kind":"assessment","classGroupId":"a","classSubjectId":"literature-a","assessmentId":"blank"},
            {"kind":"assessment","classGroupId":"a","classSubjectId":"literature-a","assessmentId":"quiz"}
        ]}
    ]);
    db.execute(
        "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE actor='staff-id'",
        [grants.to_string()],
    )
    .unwrap();
    let (scoped, scoped_cost) = measure(&db, staff("POST", editor, input)?, MARKS);
    expected["markResults"].as_array_mut().unwrap().pop();
    assert_eq!(scoped?, expected);
    assert_eq!(scoped_cost.target_rows.get(), 3);
    cost.check(
        "get-assessment-editor-context",
        3,
        Budget {
            calls: 20,
            targeted: 1,
            rows: 31,
            steps: 800,
        },
    );
    assert_eq!(homeroom_cost.targeted.get(), 1);
    assert_eq!(scoped_cost.targeted.get(), 1);
    Ok(())
}
