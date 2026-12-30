use super::*;

mod fixtures;
use fixtures::*;

#[edaya_foundation::scenario]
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
    let results = dispatch_request(&db, summary()?)?;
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
        let contributions = student["contributions"].as_array().unwrap();
        assert_eq!(contributions.len(), 2);
        for mark in contributions {
            assert_eq!(standing(mark), sheet);
        }
    }
    let result = dispatch_request(&db, family("p1")?)?;
    assert_eq!(standing(&result["sections"][0]), ranked(1, 3));
    assert_eq!(result["sections"][0]["average"], 14.0);
    assert_eq!(standing(&result["marks"][0]), ranked(1, 3));
    db.execute(
        "UPDATE grade_levels SET doc=json_set(doc,'$.gradingPolicies[0].revision',3) WHERE id='g0'",
        [],
    )
    .unwrap();
    db.execute("UPDATE assessment_results SET doc=json_set(doc,'$.calculation',json(?)) WHERE student='s1'", [grade().to_string()]).unwrap();
    let result = dispatch_request(&db, family("p1")?)?;
    assert_eq!(result["calculationReady"], false);
    assert!(result["average"].is_null());
    assert_eq!(standing(&result["sections"][0]), none);
    assert_eq!(standing(&result["marks"][0]), ranked(1, 1));
    Ok(())
}

#[edaya_foundation::scenario]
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
    let summary = dispatch_request(&db, summary()?)?;
    let teacher = &summary["students"][0]["contributions"];
    assert_eq!(teacher[0]["assessmentId"], "quiz002");
    assert_eq!(teacher[1]["assessmentId"], "quiz");
    let result = dispatch_request(&db, family("annual")?)?;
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

#[edaya_foundation::scenario]
fn mark_order_and_sheet_order_remain_distinct_across_subjects() -> Result<()> {
    let db = across_subjects();
    // The same decimals sum to different IEEE-754 values in reverse order.
    let teacher = dispatch_request(&db, summary()?)?;
    assert_eq!(teacher["students"][0]["average"], 0.19999999999999998);
    let family = dispatch_request(&db, family("p1")?)?;
    let sections = &family["sections"];
    assert_eq!(sections[0]["subjectId"], "art");
    assert_eq!(sections[0]["rank"], 1);
    assert_eq!(sections[1]["subjectId"], "literature");
    assert_eq!(sections[1]["grading"]["value"], 0.20000000000000004);
    assert_eq!(sections[1]["rank"], 8);
    assert_eq!(sections[1]["participantCount"], 8);
    Ok(())
}
