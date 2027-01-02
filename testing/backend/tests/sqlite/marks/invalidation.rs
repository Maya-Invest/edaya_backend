use edaya_school::{
    domain::reporting::results::{Aggregation, Report},
    ports::reporting::Reports,
};

use super::*;

fn snapshot(db: &Database) -> [String; 14] {
    [
        "grade_levels",
        "assessment_events",
        "assessment_results",
        "dashboard_events",
        "dashboard_grading",
        "grade_scores",
        "family_marks",
        "report_cards",
        "dashboard_reports",
        "command_receipts",
        "command_audit",
        "command_outbox",
        "message_deliveries",
        "notification_outbox",
    ]
    .map(|table| {
        let columns = edaya_foundation::columns(db, table).join(",");
        let sql =
            format!("SELECT json_group_array(json_array({columns}) ORDER BY rowid) FROM {table}");
        db.query_row(&sql, [], |r| r.get(0)).unwrap()
    })
}

fn configure(db: &mut Database) -> Result<Value> {
    post(
        db,
        "commands/configure-report-settings",
        json!({"gradeLevelId":"g0","academicYearId":"y1","expectedRevision":0,"passThreshold":5,"requestId":"setting"}),
    )
}

fn read(db: &Database, id: &str) -> Report {
    Store::open(FixtureSql(db), &SchoolId::new("eden").unwrap())
        .unwrap()
        .report(id)
        .unwrap()
        .unwrap()
}

fn write_second_sheet(db: &mut Database) {
    teacher_request(db,"POST","commands/create-assessment",json!({"id":"next","title":"Second quiz","classGroupId":"a","classSubjectId":"literature-a","periodId":"p1","lessonSessionId":"lesson-1","kind":"quiz","maxScore":20})).unwrap();
    teacher_request(db,"POST","commands/record-assessment-results",json!({"requestId":"next-marks","assessmentId":"next","expectedRevision":0,"expectedGradingRevision":1,"results":[{"id":"second","studentId":"s1","score":17}]})).unwrap();
}

fn submit(db: &mut Database) -> Result<Value> {
    teacher_request(
        db,
        "POST",
        "commands/submit-assessment-marks",
        json!({"requestId":"submit-next","assessmentId":"next","expectedRevision":1}),
    )
}

struct Case {
    row: Report,
    on_marks: bool,
    on_configuration: bool,
}

fn matrix() -> (Database, Vec<Case>) {
    let mut db = report_db();
    run_grading(&mut db);
    post(
        &mut db,
        "commands/generate-report-card-result",
        json!({"studentId":"s1","periodId":"p1","id":"direct"}),
    )
    .unwrap();
    let base = read(&db, "direct");
    let source = |id: &str| {
        Some(Aggregation {
            source: "report_cards".into(),
            source_period_ids: vec![id.into()],
            period_weights_by_period_id: None,
            source_report_versions: None,
        })
    };
    let mut cases = vec![];
    for (id, on_marks, on_configuration) in [
        ("direct", true, true),
        ("other-student", false, true),
        ("unrelated", false, true),
        ("aggregate", true, true),
        ("stale", true, true),
        ("published", false, false),
        ("revision", true, true),
        ("old-source", false, true),
        ("moved-in", false, true),
        ("moved-out", false, false),
        ("another-year", false, false),
        ("other-grade", false, false),
        ("other-year", false, false),
    ] {
        let mut row = base.clone();
        row.id = id.into();
        if id == "other-student" {
            row.student_id = StudentId::new("s2").unwrap();
        } else if id != "direct" {
            row.period_id = id.into();
            db.execute("INSERT INTO academic_periods(doc) SELECT json_set(doc,'$.id',?) FROM academic_periods WHERE id='p1'",[id]).unwrap();
        }
        match id {
            "aggregate" | "stale" | "published" | "revision" | "old-source" => {
                row.aggregation = source("p1")
            }
            "other-grade" => row.grade_level_id = GradeId::new("g2").unwrap(),
            "other-year" => row.academic_year_id = YearId::new("y2").unwrap(),
            _ => {}
        }
        if id == "stale" {
            row.calculation_stale = true;
            row.rank = None;
        }
        if matches!(
            id,
            "published" | "revision" | "old-source" | "moved-in" | "moved-out" | "another-year"
        ) {
            let mut revision = row.snapshot();
            revision.version = 9;
            row = row.publish(base.generated_at);
            if id == "revision" {
                row.aggregation = source("unrelated");
            } else if id == "old-source" {
                revision.aggregation = source("unrelated");
            }
            match id {
                "moved-in" => row.grade_level_id = GradeId::new("g2").unwrap(),
                "moved-out" => revision.grade_level_id = GradeId::new("g2").unwrap(),
                "another-year" => revision.academic_year_id = YearId::new("y2").unwrap(),
                _ => {}
            }
            if id != "published" {
                row.publication_history.push(row.snapshot());
                row.revised_draft = Some(Box::new(revision));
            }
        }
        cases.push(Case {
            row,
            on_marks,
            on_configuration,
        });
    }
    edaya_foundation::atomic(&db, |tx| {
        let repo = Store::open(FixtureSql(tx), &SchoolId::new("eden")?)?;
        for case in &cases {
            repo.store_report(&case.row)?;
        }
        Ok(())
    })
    .unwrap();
    (db, cases)
}

#[edaya_foundation::scenario]
fn marks_and_report_settings_invalidate_only_the_dependent_drafts() {
    for marks in [false, true] {
        let (mut db, cases) = matrix();
        if marks {
            write_second_sheet(&mut db);
            for case in &cases {
                assert!(read(&db, &case.row.id) == case.row);
            }
            // A marks save also restores missing or lagging dashboard projections.
            db.execute_batch(
                "DELETE FROM dashboard_reports WHERE id='direct';
                UPDATE dashboard_reports SET published=0 WHERE id='revision'",
            )
            .unwrap();
            submit(&mut db).unwrap();
            submit(&mut db).unwrap();
            assert_eq!(
                count_rows(&db, "dashboard_reports WHERE id='direct' AND published=0"),
                1
            );
            assert_eq!(
                count_rows(&db, "dashboard_reports WHERE id='revision' AND published=1"),
                1
            );
        } else {
            configure(&mut db).unwrap();
            configure(&mut db).unwrap();
        }
        for case in cases {
            let mut expected = case.row;
            let changed = if marks {
                case.on_marks
            } else {
                case.on_configuration
            };
            let actual = read(&db, &expected.id);
            if changed {
                assert_eq!(
                    actual.current().version,
                    expected.current().version + 1,
                    "{}",
                    expected.id
                );
                assert!(actual.current().calculation_stale);
                assert_eq!(actual.current().rank, None);
                assert!(expected.invalidate().unwrap());
            }
            assert!(
                actual == expected,
                "{} changed unexpectedly, marks={marks}",
                expected.id
            );
        }
    }
}

#[edaya_foundation::scenario]
fn overflow_in_a_draft_or_revision_rolls_back_the_source_and_all_projections() {
    let (mut db, _) = matrix();
    write_second_sheet(&mut db);
    db.execute_batch(
        "UPDATE report_cards SET doc=json_set(doc,'$.version',4294967295) WHERE id='aggregate'",
    )
    .unwrap();
    let before = snapshot(&db);
    assert_eq!(submit(&mut db), Err(Error::Storage));
    assert_eq!(snapshot(&db), before);
    // The overflowing revision sorts after a complete page of regular drafts.
    db.execute_batch("UPDATE report_cards SET doc=json_set(doc,'$.version',2) WHERE id='aggregate';
        UPDATE report_cards SET doc=json_set(doc,'$.revisedDraft.version',4294967295) WHERE id='revision';
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<129)
        INSERT INTO academic_periods(doc) SELECT json_set(doc,'$.id','batch-'||i)
            FROM seq,academic_periods WHERE id='p1';
        INSERT INTO report_cards(doc)
            SELECT json_set(r.doc,'$.id',p.id,'$.periodId',p.id)
            FROM report_cards r,academic_periods p WHERE r.id='direct' AND p.id LIKE 'batch-%'").unwrap();
    let before = snapshot(&db);
    assert_eq!(configure(&mut db), Err(Error::Storage));
    assert_eq!(snapshot(&db), before);
    db.execute_batch(
        "UPDATE report_cards SET doc=json_set(doc,'$.revisedDraft.version',9) WHERE id='revision'",
    )
    .unwrap();
    configure(&mut db).unwrap();
    assert_eq!(
        count_rows(
            &db,
            "report_cards WHERE id LIKE 'batch-%' AND doc->>'$.version'=3 AND doc->>'$.calculationStale'"
        ),
        129
    );
    assert_eq!(read(&db, "revision").current().version, 10);
}

#[edaya_foundation::scenario]
fn late_notification_failure_rolls_back_the_sheet_and_dependent_reports() {
    let (mut db, _) = matrix();
    write_second_sheet(&mut db);
    let before = snapshot(&db);
    db.execute_batch("CREATE TRIGGER fail_notification AFTER INSERT ON command_outbox
        WHEN NEW.event='assessment.result_recorded'
          AND EXISTS(SELECT 1 FROM report_cards WHERE id='aggregate' AND doc->>'$.calculationStale')
          AND EXISTS(SELECT 1 FROM report_cards WHERE id='revision' AND doc->>'$.revisedDraft.version'=10)
          AND EXISTS(SELECT 1 FROM grade_scores WHERE assessment='next' AND score=17)
        BEGIN SELECT RAISE(ABORT,'notify failed'); END;").unwrap();
    assert_eq!(submit(&mut db), Err(Error::Storage));
    assert_eq!(snapshot(&db), before);
    db.execute_batch("DROP TRIGGER fail_notification").unwrap();
    submit(&mut db).unwrap();
    assert_eq!(read(&db, "revision").current().version, 10);
    assert_eq!(
        count_rows(
            &db,
            "command_outbox WHERE resource='next' AND event='assessment.result_recorded'"
        ),
        1
    );
}

#[edaya_foundation::scenario]
fn report_invalidation_intent_uses_the_frozen_roster_or_the_configured_grade_and_year() -> Result<()>
{
    use edaya_school::{
        domain::reporting::results::ReportChange,
        ports::{assessments::Assessments, reporting::ReportInvalidation},
        services::reporting::invalidation,
    };
    use std::cell::RefCell;
    #[derive(Default)]
    struct Changes(RefCell<Vec<Value>>);
    impl ReportInvalidation for Changes {
        fn invalidate_reports(&self, change: ReportChange<'_>) -> Result<()> {
            self.0.borrow_mut().push(match change {
                ReportChange::Submitted { period, students } => json!([period, students]),
                ReportChange::Configuration { grade, year } => json!([grade, year]),
            });
            Ok(())
        }
    }
    let mut db = marks_db();
    let sheet = |db: &Database| {
        Store::open(FixtureSql(db), &SchoolId::new("eden")?)?
            .assessment("quiz")?
            .ok_or(Error::Storage)
    };
    let changes = Changes::default();
    invalidation::sheet_changed(&changes, &sheet(&db)?)?;
    assert!(changes.0.borrow().is_empty());
    teacher_request(
        &mut db,
        "POST",
        "commands/record-assessment-results",
        write_scores(),
    )?;
    teacher_request(
        &mut db,
        "POST",
        "commands/submit-assessment-marks",
        json!({"assessmentId":"quiz","expectedRevision":1,"requestId":"submit"}),
    )?;
    invalidation::sheet_changed(&changes, &sheet(&db)?)?;
    invalidation::configuration_changed(&changes, &GradeId::new("g0")?, &YearId::new("y1")?)?;
    assert_eq!(
        changes.0.into_inner(),
        [json!(["p1", ["s1"]]), json!(["g0", "y1"])]
    );
    Ok(())
}

const GENERATE: &str = "commands/generate-report-card-result";
const PUBLISH: &str = "commands/publish-report-card-result";

fn review(row: &Value) -> Value {
    json!({"id":"report","periodId":"p1","studentId":"s1",
        "reviewedDraftVersion":row["version"],"reviewedGradingRevision":row["gradingPolicyRevision"],
        "reviewedReportConfigurationRevision":row["reportConfigurationRevision"]})
}

fn transferred_revision() -> Result<(Database, Value, Value)> {
    let mut db = report_db();
    db.execute_batch("
        UPDATE classes SET doc=json_set(doc,'$.academicYearId','y1') WHERE id='b';
        INSERT INTO academic_periods(doc) SELECT json_set(doc,'$.id','p2') FROM academic_periods WHERE id='p1';
        INSERT INTO academic_periods(doc) SELECT json_set(doc,'$.id','p3') FROM academic_periods WHERE id='p1';
    ").unwrap();
    post(
        &mut db,
        "commands/configure-grading",
        json!({"requestId":"other-grade","gradeLevelId":"g1","academicYearId":"y1","scaleId":"letters","expectedRevision":0,"confirmed":true}),
    )?;
    run_grading(&mut db);
    let input = |period| {
        json!({"studentId":"s1","periodId":"p1","id":"report",
        "aggregation":{"source":"assessments","sourcePeriodIds":[period]}})
    };
    let draft = post(&mut db, GENERATE, input("p2"))?;
    let original = review(&draft);
    post(&mut db, PUBLISH, original.clone())?;
    post(
        &mut db,
        "commands/transfer-student",
        json!({"enrollmentId":"e1","nextClassGroupId":"b",
        "nextEnrollmentId":"e2","effectiveAt":"2026-10-05T00:00:00Z","acknowledgedDroppedSubjectIds":["literature"]}),
    )?;
    let row = post(&mut db, GENERATE, input("p3"))?;
    assert_eq!(row["gradeLevelId"], "g0");
    assert_eq!(row["revisedDraft"]["gradeLevelId"], "g1");
    Ok((db, original, row))
}

#[edaya_foundation::scenario]
fn transfer_keeps_publication_history_and_reviews_the_new_grades_settings() -> Result<()> {
    let (mut db, original, row) = transferred_revision()?;
    configure(&mut db)?;
    assert_eq!(post(&mut db, PUBLISH, original)?, row);
    let approve = review(&row["revisedDraft"]);
    let published = post(&mut db, PUBLISH, approve.clone())?;
    assert_eq!(published["gradeLevelId"], "g1");
    assert_eq!(published["publicationHistory"][0]["gradeLevelId"], "g0");
    assert_eq!(post(&mut db, PUBLISH, approve)?, published);
    Ok(())
}

#[edaya_foundation::scenario]
fn transfer_requires_publication_access_to_both_classes_even_on_retry() -> Result<()> {
    let (mut db, original, row) = transferred_revision()?;
    let approve = review(&row["revisedDraft"]);
    for class in ["a", "b"] {
        let grant = json!([{"permission":"REPORT_CARD_PUBLISH","source":"manual",
            "academicYearId":"y1","scopes":[{"kind":"class_group","classGroupId":class}]}]);
        db.execute(
            "UPDATE profiles SET doc=json_set(doc,'$.grants',json(?)) WHERE actor='staff-id'",
            [grant.to_string()],
        )
        .unwrap();
        assert_eq!(
            post(&mut db, PUBLISH, original.clone()),
            Err(Error::Forbidden)
        );
        assert_eq!(
            post(&mut db, PUBLISH, approve.clone()),
            Err(Error::Forbidden)
        );
    }
    Ok(())
}

fn scale_to_ten(db: &mut Database) -> Result<()> {
    post(
        db,
        "commands/configure-grade-scale",
        json!({"requestId":"scale2","id":"letters",
        "expectedRevision":1,"action":"metadata","metadata":{"name":"Out of ten","minScore":0,"maxScore":10}}),
    )?;
    Ok(())
}

fn rescale(db: &mut Database, grade: &str) -> Result<()> {
    post(
        db,
        "commands/configure-grading",
        json!({"requestId":grade,"gradeLevelId":grade,
        "academicYearId":"y1","scaleId":"letters","expectedRevision":1,"confirmed":true}),
    )?;
    run_grading(db);
    Ok(())
}

#[edaya_foundation::scenario]
fn a_scale_can_be_chosen_before_the_year_starts_but_not_after_it_ends() -> Result<()> {
    let (mut db, _, _) = transferred_revision()?;
    scale_to_ten(&mut db)?;
    let grade: String = db
        .query_row(
            "SELECT grade FROM (SELECT doc->>'$.gradeLevelId' AS grade FROM classes WHERE id='a')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    db.execute_batch("UPDATE years SET doc=json_set(doc,'$.startDate','2020-09-01T00:00:00.000Z','$.endDate','2021-07-01T00:00:00.000Z') WHERE id='y1'").unwrap();
    let closed = rescale(&mut db, &grade);
    assert!(
        matches!(
            closed,
            Err(Error::Conflict("GRADING_CURRENT_YEAR_REQUIRED", _))
        ),
        "{closed:?}"
    );
    db.execute_batch("UPDATE years SET doc=json_set(doc,'$.startDate','2090-09-01T00:00:00.000Z','$.endDate','2091-07-01T00:00:00.000Z') WHERE id='y1'").unwrap();
    rescale(&mut db, &grade)?;
    let policy: String = db
        .query_row(
            "SELECT doc->>'$.gradingPolicies[0].status' FROM grade_levels WHERE id=?",
            [&grade],
            |r| r.get(0),
        )
        .unwrap();
    assert_ne!(policy, "failed");
    Ok(())
}

#[edaya_foundation::scenario]
fn grading_rebuilds_only_the_transferred_revision_and_keeps_its_sources() -> Result<()> {
    let (mut db, _, row) = transferred_revision()?;
    scale_to_ten(&mut db)?;
    let get = |db: &mut Database| request(db, "GET", "entities/results/report", json!({}));
    rescale(&mut db, "g0")?;
    assert_eq!(get(&mut db)?, row);
    let setting = json!({"requestId":"setting-b","gradeLevelId":"g1","academicYearId":"y1",
        "expectedRevision":0,"passThreshold":5});
    for _ in 0..2 {
        post(
            &mut db,
            "commands/configure-report-settings",
            setting.clone(),
        )?;
    }
    let stale = get(&mut db)?;
    assert_eq!(stale["revisedDraft"]["calculationStale"], true);
    assert_eq!(stale["revisedDraft"]["version"], 3);
    assert!(matches!(
        post(&mut db, PUBLISH, review(&stale["revisedDraft"])),
        Err(Error::Conflict("REPORT_CARD_SOURCE_REVISION_CONFLICT", _))
    ));
    rescale(&mut db, "g1")?;
    let rebuilt = get(&mut db)?;
    let draft = &rebuilt["revisedDraft"];
    assert_eq!(draft["calculationStale"], false);
    assert_eq!(draft["classGroupId"], "b");
    assert_eq!(draft["gradingPolicyRevision"], 2);
    assert_eq!(draft["reportConfigurationRevision"], 1);
    assert_eq!(draft["aggregation"], row["revisedDraft"]["aggregation"]);
    assert_eq!(rebuilt["aggregation"], row["aggregation"]);
    let published = post(&mut db, PUBLISH, review(draft))?;
    assert_eq!(
        published["publicationHistory"][0]["aggregation"],
        row["aggregation"]
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn recalculated_revision_gets_its_rank_in_the_new_class() -> Result<()> {
    let mut db = report_db();
    run_grading(&mut db);
    let input = json!({"studentId":"s1","periodId":"p1","id":"report"});
    let draft = post(&mut db, GENERATE, input.clone())?;
    post(&mut db, PUBLISH, review(&draft))?;
    // The archived class predates the student's placement in A.
    db.execute_batch(
        "
        UPDATE classes SET doc=json_set(doc,'$.academicYearId','y1') WHERE id='b';
        UPDATE report_cards SET doc=json_set(doc,'$.classGroupId','b','$.gradeLevelId','g1');
    ",
    )
    .unwrap();
    let row = post(&mut db, GENERATE, input)?;
    assert_eq!(row["revisedDraft"]["rank"], 1);
    configure(&mut db)?;
    assert_eq!(read(&db, "report").current().rank, None);
    scale_to_ten(&mut db)?;
    rescale(&mut db, "g0")?;
    let rebuilt = read(&db, "report");
    assert_eq!(rebuilt.current().overall_average, Some(7.0));
    assert_eq!(rebuilt.current().rank, Some(1));
    assert_eq!(rebuilt.overall_average, Some(70.0));
    Ok(())
}

#[edaya_foundation::scenario]
fn settings_use_the_publication_scope_for_older_revisions_without_scope_fields() -> Result<()> {
    let (mut db, _) = matrix();
    db.execute_batch(
        "UPDATE report_cards SET doc=json_remove(doc,'$.revisedDraft.gradeLevelId',
         '$.revisedDraft.academicYearId') WHERE id='revision'",
    )
    .unwrap();
    configure(&mut db)?;
    assert_eq!(
        count_rows(
            &db,
            "report_cards WHERE id='revision'
        AND doc->>'$.revisedDraft.version'=10 AND doc->>'$.revisedDraft.calculationStale'
        AND doc->>'$.revisedDraft.rank' IS NULL AND doc->>'$.status'='published'"
        ),
        1
    );
    Ok(())
}
