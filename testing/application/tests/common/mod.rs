use edaya_foundation::FixtureSql;
use edaya_school::domain::{Result, SchoolId};
pub fn policy(id: &SchoolId) -> Result<edaya_platform::domain::Effective> {
    let db = edaya_foundation::Database::open_in_memory().unwrap();
    db.execute_batch(edaya_sqlite::platform::SCHEMA).unwrap();
    let fixture: edaya_sqlite::platform::InitialPlatform =
        serde_json::from_str(include_str!("../../../backend/fixtures/platform.json")).unwrap();
    fixture.initialize(&FixtureSql(&db))?;
    edaya_platform::services::policies::published_policy(
        &edaya_sqlite::platform::PlatformStore::new(FixtureSql(&db)),
        id,
    )
}
