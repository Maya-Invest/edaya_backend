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
        if matches!(id, "published" | "revision" | "old-source") {
            let mut revision = row.snapshot();
            revision.version = 9;
            row = row.publish(base.generated_at);
            if id == "revision" {
                row.aggregation = source("unrelated");
            } else if id == "old-source" {
                revision.aggregation = source("unrelated");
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
