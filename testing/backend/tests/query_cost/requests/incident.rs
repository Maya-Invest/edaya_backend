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
    for n in [1, 10, 100, 1000] {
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
        // Both plans use 114 VM steps. Allow ~10% headroom and no extra reads or rows.
        cost.check(
            "incident-by-id",
            n,
            Budget {
                calls: 6,
                targeted: 1,
                rows: 9,
                steps: 126,
            },
        );
        assert_eq!(cost.rows.get(), 9);
        assert_eq!(cost.target_rows.get(), 1);

        // Class b belongs to another Academic year. Keep n visible cases in year y1.
        db.execute_batch(
            "INSERT INTO incidents(doc)
             SELECT json_set(json_remove(doc,'$.lessonSessionId'),'$.id','hidden','$.classGroupId','b')
             FROM incidents WHERE id='case';",
        ).unwrap();
        let mut lookup = staff("GET", "entities/incidents/hidden", json!({}))?;
        lookup.year = Some(YearId::new("y1")?);
        let (hidden, cost) = measure(&db, lookup, "FROM incidents WHERE");
        assert_eq!(hidden, Err(Error::Missing));
        cost.check(
            "incident-hidden",
            n,
            Budget {
                calls: 7,
                targeted: 1,
                rows: 9,
                steps: 126,
            },
        );
        assert_eq!(cost.rows.get(), 9);
        assert_eq!(cost.target_rows.get(), 0);
        db.execute("DELETE FROM incidents WHERE id='hidden'", [])
            .unwrap();
    }
    Ok(())
}
