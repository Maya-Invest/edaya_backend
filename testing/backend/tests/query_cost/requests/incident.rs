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

#[test]
fn incident_pages() -> Result<()> {
    let mut db = curriculum_school();
    post(
        &mut db,
        "commands/record-incident",
        json!({
            "id":"case","schoolId":"eden","classGroupId":"a",
            "title":"École %_!","description":"Details","date":"2026-11-10T09:15:00Z",
            "kind":"major_infraction"
        }),
    )?;
    let expected = json!({
        "id":"case","schoolId":"eden","classGroupId":"a",
        "title":"École %_!","description":"Details","date":"2026-11-10T09:15:00.000Z",
        "kind":"major_infraction","status":"open","reporterId":"staff-id",
        "createdAt":"2026-09-01T08:30:00.000Z","updatedAt":"2026-09-01T08:30:00.000Z"
    });
    for n in [1, 10, 100, 1000] {
        db.execute("WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM nums WHERE i+1<?1)
            INSERT OR IGNORE INTO incidents(doc)
            SELECT json_set(doc,'$.id','case'||i,'$.title','Unrelated '||i) FROM incidents CROSS JOIN nums WHERE id='case' AND i<?1", [n]).unwrap();
        assert_eq!(count_rows(&db, "incidents"), n);
        for (action, response) in [("list", json!([expected])), ("count", json!({"count":n}))] {
            let input = json!({"status":"open","$limit":1,"$orderBy":[{"field":"date","direction":"desc"}]});
            let (result, cost) = measure(
                &db,
                staff("POST", &format!("entities/incidents/{action}"), input)?,
                "FROM incidents ",
            );
            assert_eq!(result?, response);
            cost.check(
                &format!("incident-{action}"),
                n,
                Budget {
                    calls: 6,
                    targeted: 1,
                    rows: 9,
                    // The tied sort examines each visible row. Give the
                    // measured slopes (24 and 15) about 10% headroom.
                    steps: if action == "list" {
                        150 + 27 * n as i32
                    } else {
                        146 + 17 * n as i32
                    },
                },
            );
        }
        // One distinct non-ASCII title is needed for both nested terms.
        let search = json!({"$or":[{"title":{"$contains":"école %_"}},{"title":{"$contains":"missing"}}],"$limit":1});
        let (result, cost) = measure(
            &db,
            staff("POST", "entities/incidents/list", search)?,
            "FROM incidents ",
        );
        assert_eq!(result?, json!([expected]));
        cost.check(
            "incident-title",
            n,
            Budget {
                calls: 7,
                targeted: 2,
                rows: 10,
                // Two title terms cost 56 steps per extra incident.
                steps: 248 + 62 * n as i32,
            },
        );
    }
    Ok(())
}

#[test]
fn incident_children_page_at_the_entity_boundary() -> Result<()> {
    let mut db = curriculum_school();
    post(
        &mut db,
        "commands/record-incident",
        json!({
            "id":"case","schoolId":"eden","classGroupId":"a",
            "title":"Incident","description":"Details","date":"2026-11-10T09:15:00Z",
            "kind":"major_infraction"
        }),
    )?;
    post(
        &mut db,
        "commands/configure-disciplinary-action",
        json!({"name":"Warning","id":"warning"}),
    )?;
    let participant = json!({"id":"p-case","incidentId":"case","studentId":"s1","role":"subject","createdAt":"2026-09-01T08:30:00.000Z"});
    let applied = json!({"id":"a-case","schoolId":"eden","incidentId":"case","studentId":"s1","disciplinaryActionId":"warning",
        "assignedByStaffId":"staff-id","status":"active","createdAt":"2026-09-01T08:30:00.000Z","updatedAt":"2026-09-01T08:30:00.000Z"});
    for n in [1, 10, 100, 1000] {
        db.execute("WITH RECURSIVE nums(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM nums WHERE i+1<?1)
            INSERT OR IGNORE INTO incidents(doc)
            SELECT json_set(doc,'$.id','case'||i) FROM incidents CROSS JOIN nums WHERE id='case' AND i<?1", [n]).unwrap();
        db.execute(
            "INSERT OR IGNORE INTO incident_participants(doc)
            SELECT json_set(?1,'$.id','p-'||id,'$.incidentId',id) FROM incidents",
            [participant.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT OR IGNORE INTO applied_discipline(doc)
            SELECT json_set(?1,'$.id','a-'||id,'$.incidentId',id) FROM incidents",
            [applied.to_string()],
        )
        .unwrap();
        for (entity, table, expected) in [
            (
                "student-incident-involvements",
                "incident_participants",
                &participant,
            ),
            (
                "student-disciplinary-actions",
                "applied_discipline",
                &applied,
            ),
        ] {
            assert_eq!(count_rows(&db, table), n);
            for (action, response) in [("list", json!([expected])), ("count", json!({"count":n}))] {
                let input = json!({"studentId":"s1","$orderBy":[{"field":"createdAt","direction":"desc"}],"$limit":1});
                let (result, cost) = measure(
                    &db,
                    staff("POST", &format!("entities/{entity}/{action}"), input)?,
                    "JOIN incidents ",
                );
                assert_eq!(result?, response);
                cost.check(
                    &format!("{entity}-{action}"),
                    n,
                    Budget {
                        calls: 6,
                        targeted: 1,
                        rows: 9,
                        // Both joins use 22 steps per list row and 16 per count row.
                        steps: if action == "list" {
                            136 + 25 * n as i32
                        } else {
                            127 + 18 * n as i32
                        },
                    },
                );
            }
        }
    }
    Ok(())
}
