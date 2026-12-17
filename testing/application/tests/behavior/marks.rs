use super::*;

fn quiz(s: &mut School) {
    s.enroll();

    let quiz = json!({"id":"quiz","title":"Quiz","classGroupId":"a","classSubjectId":"literature-a","periodId":"p1","lessonSessionId":"lesson-1","kind":"quiz","maxScore":20});
    let saved = s.as_role(Teacher, CreateQuiz, quiz.clone());
    assert_eq!(saved, s.as_role(Teacher, CreateQuiz, quiz));
}
fn score() -> Value {
    json!({"requestId":"score","assessmentId":"quiz","id":"first","studentId":"s1","expectedRevision":0,"score":14})
}
#[test]
fn a_rejected_marks_batch_leaves_the_sheet_writable_and_submission_freezes_the_score() {
    // Compulsory participation starts with the original enrollment even if the host clock is later.
    with_fixture(
        |seed| seed["subjects"][0]["isOptional"] = json!(false),
        |s| {
            quiz(s);
            let batch = json!({"requestId":"batch","assessmentId":"quiz","expectedRevision":0,"results":[
            {"id":"first","studentId":"s1","score":10},{"id":"other","studentId":"s2","score":17}]});
            s.fails(
                Teacher,
                WriteMarks,
                batch,
                Failure::Conflict("ACTIVE_ENROLLMENT_REQUIRED".into()),
            );
            let mut mark = s.as_role(Teacher, WriteMark, score());
            assert_eq!(mark["score"], 14.0);
            s.fails(
                Teacher,
                EditQuiz,
                json!({"assessmentId":"quiz","maxScore":12}),
                Failure::Conflict("SCORE_EXCEEDS_MAX_SCORE".into()),
            );
            let submit = json!({"requestId":"submit","assessmentId":"quiz","expectedRevision":1});
            let locked = s.as_role(Teacher, SubmitMarks, submit.clone());
            assert_eq!(locked["marksStatus"], "submitted");
            s.restart();
            assert_eq!(s.as_role(Teacher, SubmitMarks, submit), locked);
            s.fails(
                Teacher,
                EditQuiz,
                json!({"assessmentId":"quiz","title":"Edited"}),
                Failure::Conflict("ASSESSMENT_MARKS_FROZEN".into()),
            );
            // Submission stamps the stored mark. Replaying the original command reads this revision.
            assert_eq!(mark["revision"], 0);
            mark["revision"] = json!(1);
            assert_eq!(s.as_role(Teacher, WriteMark, score()), mark);
            locked["marksStatus"].clone()
        },
    )
}
#[test]
fn compliance_edits_keep_the_numeric_grade_and_cannot_reassign_the_mark() {
    // Compulsory participation starts with the original enrollment even if the host clock is later.
    with_fixture(
        |seed| seed["subjects"][0]["isOptional"] = json!(false),
        |s| {
            quiz(s);
            let before = s.as_role(Teacher, WriteMark, score());
            let mut command = json!({"assessmentId":"quiz","requestId":"late","id":"first","studentId":"s2","expectedRevision":1,"status":"late","notes":"  Received  "});
            s.fails(
                Teacher,
                Compliance,
                command.clone(),
                Failure::Conflict("MARK_TARGET_IMMUTABLE".into()),
            );
            command["studentId"] = json!("s1");
            let after = s.as_role(Teacher, Compliance, command.clone());
            assert_eq!(after["score"], before["score"]);
            assert_eq!(after["originalEntry"], before["originalEntry"]);
            assert_eq!(after["status"], "late");
            assert_eq!(after["notes"], "Received");
            s.restart();
            assert_eq!(s.as_role(Teacher, Compliance, command), after);
            let duplicate = json!({"assessmentId":"quiz","requestId":"dup","id":"other","studentId":"s1","expectedRevision":2,"score":11});
            s.fails(
                Teacher,
                WriteMark,
                duplicate,
                Failure::Conflict("DUPLICATE_ASSESSMENT_MARK".into()),
            );
            // JavaScript emits whole-number scores without a decimal point.
            let score = after["score"].as_f64().expect("numeric grade");
            assert_eq!(score, 14.0);
            json!([score, after["status"], after["notes"]])
        },
    )
}

#[test]
fn joining_an_optional_course_does_not_allow_retroactive_marks() {
    scenario(|s| {
        s.enroll();
        s.ok(SelectCourse,json!({"requestId":"choose","expectedRevisions":{"literature-a":0},"operations":[{"studentClassEnrollmentId":"e1","classSubjectId":"literature-a","selection":{"scope":"annual"}}]}));
        let quiz = json!({"id":"quiz","title":"Before selection","classGroupId":"a","classSubjectId":"literature-a","periodId":"p1","startsAt":"2026-09-02T09:00:00Z","endsAt":"2026-09-02T10:00:00Z","kind":"quiz","maxScore":20});
        s.as_role(Teacher, CreateQuiz, quiz);
        s.fails(
            Teacher,
            WriteMark,
            score(),
            Failure::Conflict("ACTIVE_ENROLLMENT_REQUIRED".into()),
        );
        let schedule = s.as_role(
            Teacher,
            TeacherSchedule,
            json!({"teacherId":"teacher-id","startDate":"2026-09-02","endDate":"2026-09-02"}),
        );
        assert_eq!(schedule["events"].as_array().unwrap().len(), 1);
        let title = &schedule["events"][0]["title"];
        assert_eq!(title, "Before selection", "{schedule}");
        title.clone()
    })
}
