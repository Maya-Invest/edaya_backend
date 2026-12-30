use super::*;

fn add_target(db: &Database, i: u32, teacher: &str) {
    db.execute(
        "INSERT INTO feedback_targets(doc)
         SELECT json_set(doc,'$.id','t'||?1,'$.teacherId',?2)
         FROM feedback_targets WHERE id='fft:c:lit-a'",
        rusqlite::params![i, teacher],
    )
    .unwrap();
    db.execute(
        "INSERT INTO feedback_slots(doc)
         SELECT json_set(doc,'$.id','slot'||?1,'$.targetId','t'||?1)
         FROM feedback_slots WHERE target='fft:c:lit-a'",
        [i],
    )
    .unwrap();
}

#[test]
fn family_feedback_campaign() -> Result<()> {
    let mut db = survey();
    post(
        &mut db,
        "commands/open-family-feedback-campaign",
        json!({"requestId":"open","id":"c"}),
    )?;
    let mut previous = 1;
    // Seven fixed reads plus one per 100 distinct teachers. One tally row
    // per target. VM ceilings allow ~10% above 137 + 70 per target.
    for (n, steps) in [(1, 230), (10, 930), (50, 4010), (100, 7860), (101, 7930)] {
        for i in previous..n {
            add_target(&db, i, "teacher-id");
        }
        previous = n;
        let req = staff(
            "POST",
            "queries/get-family-feedback-campaign",
            json!({"id":"c"}),
        )?;
        let (response, cost) = measure(&db, req, "feedback_responses r ON r.slot=s.id");
        assert_eq!(response?, expected_campaign(n));
        assert_eq!(cost.target_rows.get(), n as usize);
        cost.check(
            "get-family-feedback-campaign",
            n,
            Budget {
                calls: 8,
                targeted: 1,
                rows: 8 + n as usize,
                steps,
            },
        );
    }
    Ok(())
}

fn expected_campaign(n: u32) -> Value {
    let targets: Vec<_> = (0..n).map(|i| {
        let id = if i==0 { "fft:c:lit-a".to_owned() } else { format!("t{i}") };
        json!({
            "id":id,"campaignId":"c","canModerate":true,"classGroupId":"a",
            "classNameSnapshot":"Class A","classSubjectId":"literature-a",
            "commentCount":0,"completedSlotCount":0,"eligibleSlotCount":1,"hasSnapshot":false,
            "subjectId":"literature","subjectNameSnapshot":"Literature","teacherAssignmentId":"lit-a",
            "teacherId":"teacher-id","teacherNameSnapshot":"Jules Cole"
        })
    }).collect();
    let opened = "2026-09-01T08:30:00.000Z";
    let questions = json!([{"id":"q","label":"Pace","order":1}]);
    let mut campaign = json!({
        "id":"c","title":"Autumn","academicPeriodId":"p1","academicYearId":"y1",
        "allowComment":true,"classCount":1,"classGroupIds":["a"],"closesAt":"2026-09-09T08:30:00.000Z",
        "completedSlotCount":0,"eligibleSlotCount":n,"targetCount":n,"targets":targets,
        "createdAt":opened,"openedAt":opened,"opensAt":opened,"updatedAt":opened,"status":"open",
        "templateId":"f","templateTitle":"Feedback",
        "template":{
            "allowComment":true,"createdAt":opened,"id":"f","isDefault":false,
            "questions":questions,"title":"Feedback","updatedAt":opened
        },
        "templateSnapshot":{"allowComment":true,"questions":questions,"templateId":"f","title":"Feedback"}
    });
    if n == 0 {
        campaign["status"] = json!("draft");
        for key in ["openedAt", "templateSnapshot"] {
            campaign.as_object_mut().unwrap().remove(key);
        }
    }
    campaign
}

#[test]
fn campaign_summaries_never_read_private_responses() -> Result<()> {
    let mut db = survey();
    post(
        &mut db,
        "commands/open-family-feedback-campaign",
        json!({"requestId":"open","id":"c"}),
    )?;
    let request = staff(
        "POST",
        "queries/list-family-feedback-campaigns",
        json!({"teacherId":"teacher-id"}),
    )?;
    let (result, cost) = measure(&db, request, "feedback_responses");
    let mut expected = expected_campaign(1);
    for key in ["template", "templateSnapshot", "targets"] {
        expected.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(result?, json!([expected]));
    assert_eq!(cost.targeted.get(), 0);
    Ok(())
}

#[test]
fn campaign_teacher_batches_skip_empty_and_split_after_one_hundred() -> Result<()> {
    for n in [0, 100, 101] {
        let mut db = survey();
        let mut expected = expected_campaign(n);
        if n > 0 {
            post(
                &mut db,
                "commands/open-family-feedback-campaign",
                json!({"requestId":"open","id":"c"}),
            )?;
        }
        for i in 1..n {
            let teacher = format!("teacher-{i}");
            db.execute(
                "INSERT INTO teachers(doc)
                 SELECT json_set(doc,'$.id',?1) FROM teachers WHERE id='teacher-id'",
                [&teacher],
            )
            .unwrap();
            add_target(&db, i, &teacher);
            expected["targets"][i as usize]["teacherId"] = json!(teacher);
        }
        let request = staff(
            "POST",
            "queries/get-family-feedback-campaign",
            json!({"id":"c"}),
        )?;
        let (response, cost) = measure(&db, request, "FROM teachers");
        assert_eq!(response?, expected);
        let batches = (n as usize).div_ceil(100);
        assert_eq!(cost.target_rows.get(), n as usize);
        cost.check(
            "get-family-feedback-campaign-distinct",
            n,
            Budget {
                calls: 7 + batches,
                targeted: batches,
                rows: 7 + 2 * n as usize,
                // ~10% headroom above 111, 8226 and 8324 VM steps.
                steps: if n == 0 { 125 } else { 9200 },
            },
        );
    }
    Ok(())
}

#[test]
fn campaign_totals_preserve_round_order_across_batches() -> Result<()> {
    let db = survey();
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<100)
         INSERT INTO feedback_rounds(doc)
         SELECT json_set(doc,'$.id',printf('c%03d',n.i)) FROM feedback_rounds,n WHERE id='c'",
    )
    .unwrap();
    let mut draft = expected_campaign(0);
    for key in ["template", "targets"] {
        draft.as_object_mut().unwrap().remove(key);
    }
    let mut expected = vec![];
    for i in (1..=100).rev() {
        let mut row = draft.clone();
        row["id"] = json!(format!("c{i:03}"));
        expected.push(row);
    }
    expected.push(draft);
    let request = staff("POST", "queries/list-family-feedback-campaigns", json!({}))?;
    let (result, cost) = measure(&db, request, "feedback_targets");
    assert_eq!(result?, Value::Array(expected));
    cost.check(
        "list-family-feedback-campaigns",
        101,
        Budget {
            calls: 7,
            targeted: 2,
            rows: 207,
            steps: 12000,
        },
    );
    Ok(())
}
