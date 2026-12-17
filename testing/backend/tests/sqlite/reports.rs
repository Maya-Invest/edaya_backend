use super::*;

#[edaya_foundation::scenario]
fn report_modules_can_be_read_back_by_id_and_grade() {
    let mut db = school();
    let module = json!({"id":"m1","schoolId":"eden","gradeLevelId":"g0","academicYearId":"y1",
                        "name":"Sciences","shortName":"Sci","order":1,
                        "weightingMode":"subject_coefficients","createdAt":"2026-09-01T00:00:00.000Z"});
    db.execute(
        "INSERT INTO report_modules(doc) VALUES(?)",
        [module.to_string()],
    )
    .unwrap();
    assert_eq!(
        request(&mut db, "GET", "entities/report-modules/m1", json!({})).unwrap(),
        module
    );
    assert_eq!(
        post(&mut db, "entities/report-modules/one", json!({"id":"m1"})).unwrap(),
        module
    );
    assert_eq!(
        post(
            &mut db,
            "entities/report-modules/count",
            json!({"gradeLevelId":"g0"})
        )
        .unwrap(),
        json!({"count":1})
    );
    assert_eq!(
        post(
            &mut db,
            "entities/report-modules/list",
            json!({"gradeLevelId":"g0"})
        )
        .unwrap(),
        json!([module])
    );
    assert_eq!(
        post(
            &mut db,
            "entities/report-modules/list",
            json!({"gradeLevelId":"g1"})
        )
        .unwrap(),
        json!([])
    );
}
