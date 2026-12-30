use super::*;

#[test]
fn incident_by_id() -> Result<()> {
    let mut db = curriculum_school();
    teacher_request(
        &mut db,
        "POST",
        "commands/record-incident",
        json!({
            "id":"case","schoolId":"eden","classGroupId":"a","lessonSessionId":"lesson-1",
            "title":"Incident","description":"Details","date":"2026-11-10T09:15:00Z",
            "kind":"major_infraction"
        }),
    )?;
    for (n, rows, steps) in [
        (1, 9, 150),
        (10, 18, 300),
        (100, 108, 1800),
        (1000, 1008, 16700),
    ] {
        db.execute("WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM nums WHERE i+1<?1)
            INSERT OR IGNORE INTO incidents(doc)
            SELECT json_set(doc,'$.id','case'||i) FROM incidents CROSS JOIN nums WHERE id='case' AND i<?1", [n]).unwrap();
        assert_eq!(count_rows(&db, "incidents"), n);
        let (response, cost) = measure(
            &db,
            staff("GET", "entities/incidents/case", json!({}))?,
            "FROM incidents WHERE",
        );
        assert_eq!(
            response?,
            json!({
                "id":"case","schoolId":"eden","classGroupId":"a","lessonSessionId":"lesson-1",
                "title":"Incident","description":"Details","date":"2026-11-10T09:15:00.000Z",
                "kind":"major_infraction","status":"open","reporterId":"teacher-id",
                "createdAt":"2026-09-01T08:30:00.000Z","updatedAt":"2026-09-01T08:30:00.000Z"
            })
        );
        cost.check(
            "incident-by-id",
            n,
            Budget {
                calls: 6,
                targeted: 1,
                rows,
                steps,
            },
        );
    }
    Ok(())
}
