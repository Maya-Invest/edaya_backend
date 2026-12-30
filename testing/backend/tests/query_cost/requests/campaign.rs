use super::*;

#[test]
fn family_feedback_campaign() -> Result<()> {
    let mut db = survey();
    post(
        &mut db,
        "commands/open-family-feedback-campaign",
        json!({"requestId":"open","id":"c"}),
    )?;
    let mut previous = 1;
    for (n, calls, rows, steps) in [
        (1, 12, 12, 240),
        (10, 48, 57, 1460),
        (50, 208, 257, 6870),
        (100, 408, 507, 13640),
    ] {
        for i in previous..n {
            db.execute(
                "INSERT INTO feedback_targets(doc)
                SELECT json_set(doc,'$.id','t'||?1) FROM feedback_targets WHERE id='fft:c:lit-a'",
                [i],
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
        previous = n;
        let req = staff(
            "POST",
            "queries/get-family-feedback-campaign",
            json!({"id":"c"}),
        )?;
        let (response, cost) = measure(
            &db,
            req,
            "FROM feedback_slots s LEFT JOIN feedback_responses",
        );
        assert_eq!(response?, expected_campaign(n));
        cost.check(
            "get-family-feedback-campaign",
            n,
            Budget {
                calls,
                targeted: 2 * n as usize,
                rows,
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
    json!({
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
    })
}
