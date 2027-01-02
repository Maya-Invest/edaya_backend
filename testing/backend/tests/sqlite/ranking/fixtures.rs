use super::*;

pub(super) fn roster(students: usize, sheets: usize) -> Database {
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

pub(super) fn summary() -> Result<SchoolRequest> {
    teacher(
        "POST",
        "queries/get-teacher-subject-period-summary",
        json!({"classSubjectId":"literature-a","periodId":"p1"}),
    )
}

pub(super) fn family(period: &str) -> Result<SchoolRequest> {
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

pub(super) fn grade() -> Value {
    json!({"scaleId":"scale","scaleRevision":3,"policyRevision":2,"value":14.0,"reportedValue":14.0,
        "decimalPlaces":2,"roundingMode":"nearest","maximum":20.0,"mention":{"id":"ok","code":"A","label":"A"}})
}

pub(super) fn across_subjects() -> Database {
    let db = roster(8, 4);
    db.execute_batch("
        INSERT INTO subjects(doc) SELECT json_set(doc,'$.id','art','$.name','Art') FROM subjects WHERE id='literature';
        INSERT INTO class_subjects(doc) SELECT json_set(doc,'$.id','art-a','$.subjectId','art') FROM class_subjects WHERE id='literature-a';
        UPDATE assessment_events SET doc=json_set(doc,'$.classSubjectId','art-a') WHERE id='quiz003';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',0.1) WHERE id='s1-quiz';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',0.2,'$.id','middle') WHERE id='s1-quiz001';
        UPDATE assessment_results SET doc=json_set(doc,'$.score',0.3,'$.id','first') WHERE id='s1-quiz002';
    ").unwrap();
    db
}

pub(super) fn annual_draft(db: &Database, class: &str, sources: Value) {
    let report = json!({"id":"annual-draft","version":1,"sourceMarks":[],"pendingCorrectionIds":[],"sourceAssessments":[],
        "pendingAssessmentIds":[],"calculationStale":false,"gradeLevelId":"g0","academicYearId":"y1",
        "reportConfigurationRevision":0,"studentId":"s1","classGroupId":class,"periodId":"annual",
        "attendanceSummary":{"presentCount":0,"absenceCount":0,"excusedAbsenceCount":0,"lateCount":0,"total":0,"attendanceRate":0},
        "assessmentResultCount":0,"status":"draft","generatedAt":"2027-08-31T00:00:00.000Z","sectionResults":[],
        "aggregation":{"source":"assessments","sourcePeriodIds":sources}});
    db.execute(
        "INSERT INTO report_cards(doc) VALUES(?)",
        [report.to_string()],
    )
    .unwrap();
}
