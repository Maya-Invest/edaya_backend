use super::*;
use edaya_school::domain::assessments::{Mark, Sheet, profile};

const MARKS: &str = "FROM assessment_results WHERE assessment IN";

#[path = "../../sqlite/ranking/fixtures.rs"]
mod fixtures;
use fixtures::*;

#[test]
fn report_inputs_grow_with_submitted_marks() -> Result<()> {
    // Before indexing, each request visited 128 / 8,192 / 524,288 ranking
    // inputs. Family now reuses one marks batch for live ranking. Allow
    // about 10% VM headroom without changing the visit limits.
    for (students, sheets, teacher_steps, family_steps) in [
        (8, 4, 990, 800),
        (32, 16, 7400, 7000),
        (128, 64, 103000, 102000),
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
                    calls: 17,
                    targeted: 1,
                    rows: marks + sheets + 17,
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
fn family_ranking_visits_marks_once_across_subjects() -> Result<()> {
    let db = across_subjects();
    profile::take();
    let family = measure(&db, family("p1")?, MARKS).0?;
    let (rank, join, sheet) = profile::take();
    assert_eq!(family["sections"].as_array().unwrap().len(), 2);
    assert_eq!(rank, 32);
    assert!(join <= 96 && sheet <= 32);
    Ok(())
}

#[test]
fn annual_family_results_share_inputs_across_periods() -> Result<()> {
    // Hold the 8x4 roster and child fixed while splitting the same sheets
    // across 1, 2 and 4 source periods. Include authorization and ranking.
    for periods in [1, 2, 4] {
        let db = roster(8, 4);
        let mut expected = expected_family(8, 4);
        expected["periodId"] = json!("annual");
        let sources = (1..=periods).map(|i| format!("p{i}")).collect::<Vec<_>>();
        for id in sources.iter().skip(1).map(String::as_str).chain(["annual"]) {
            db.execute("INSERT INTO academic_periods(doc) SELECT json_set(doc,'$.id',?) FROM academic_periods WHERE id='p1'",[id]).unwrap();
        }
        for (i, quiz) in quizzes(4).enumerate() {
            let period = &sources[i * periods / 4];
            db.execute(
                "UPDATE assessment_events SET doc=json_set(doc,'$.periodId',?) WHERE id=?",
                [period, &quiz],
            )
            .unwrap();
            expected["marks"][i]["periodId"] = json!(period);
        }
        annual_draft(&db, "a", json!(sources));
        profile::take();
        let (response, cost) = measure(&db, family("annual")?, MARKS);
        assert_eq!(response?, expected);
        let (rank, join, sheet) = profile::take();
        assert_eq!(rank, 32);
        assert!(join <= 96 && sheet <= 32);
        // Previously 22/31/49 reads and 64 marks across 2/3/5 batches.
        // Only the additional period rows should grow (712-721 VM steps).
        assert_eq!(cost.target_rows.get(), 32);
        cost.check(
            "family-annual",
            periods as u32,
            Budget {
                calls: 17,
                targeted: 1,
                rows: 54 + periods,
                steps: 800,
            },
        );
    }
    Ok(())
}
