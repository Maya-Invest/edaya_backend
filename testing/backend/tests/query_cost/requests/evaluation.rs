use super::*;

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
    for (n, calls, rows, steps) in [
        (1, 17, 23, 400),
        (10, 26, 41, 900),
        (50, 66, 121, 3100),
        (100, 116, 221, 5850),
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
        let req = teacher(
            "POST",
            "queries/get-teacher-evaluation-list",
            json!({"academicYearId":"y1","classSubjectId":"literature-a","periodId":"p1"}),
        )?;
        let (response, cost) = measure(&db, req, "FROM assessment_results WHERE assessment IN");
        let mut ids = vec!["quiz".to_owned()];
        ids.extend((1..n).map(|i| format!("quiz{i}")));
        ids.sort();
        let sheets:Vec<_> = ids.into_iter().map(|id|json!({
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
                targeted: n as usize,
                rows,
                steps,
            },
        );
    }
    Ok(())
}
