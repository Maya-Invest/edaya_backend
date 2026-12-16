use super::*;
use edaya_platform::ports::PlatformChanges;
use edaya_school::ports::read_models::SchoolChanges;
use edaya_sqlite::platform::PlatformStore;

fn unavailable() -> worker::Error {
    worker::Error::RustError("School projection unavailable".into())
}
fn principal() -> Result<domain::Principal> {
    Ok(domain::Principal {
        subject: domain::SubjectId::new("school-operations").map_err(|_| unavailable())?,
        assurance: domain::Assurance::Verified,
        teacher_scope: None,
    })
}
pub(super) async fn publish(env: &Env, state: &State, school: &SchoolId) -> Result<()> {
    let repo = Store::open(Driver(state.storage().sql()), school).map_err(|_| unavailable())?;
    for _ in 0..4 {
        let Some(batch) = repo.changes(school).map_err(|_| unavailable())? else {
            return Ok(());
        };
        let through = batch.through;
        let stub = env
            .durable_object("PLATFORM")?
            .get_by_name(&Key::Platform.name())?;
        let request = PlatformRequest {
            path: "internal-school-changes".into(),
            method: "POST".into(),
            body: serde_json::to_value(batch)?,
            principal: principal()?,
        };
        let reply = internal(stub, serde_json::to_string(&request)?).await?;
        if reply.status_code() != 200 {
            return Err(unavailable());
        }
        repo.acknowledge(through).map_err(|_| unavailable())?;
    }
    wake_before(state, 500).await
}
pub(super) async fn retries(platform: &Platform) -> Result<()> {
    let repo = PlatformStore::new(Driver(platform.state.storage().sql()));
    for _ in 0..4 {
        let Some(ticket) = repo.pending_retry().map_err(|_| unavailable())? else {
            return Ok(());
        };
        let policy = edaya_platform::services::capabilities(&repo, &ticket.school)
            .map_err(|_| unavailable())?;
        if !policy.active {
            return Err(unavailable());
        }
        let req = SchoolRequest {
            school: ticket.school.clone(),
            principal: principal()?,
            actor: None,
            kind: None,
            year: None,
            policy: Some(Box::new(policy)),
            body: serde_json::to_value(&ticket)?,
            method: "POST".into(),
            path: "internal-operation-retry".into(),
        };
        let stub = platform
            .env
            .durable_object("SCHOOLS")?
            .get_by_name(&Key::School(ticket.school.as_str().to_owned()).name())?;
        let mut res = internal(stub, serde_json::to_string(&req)?).await?;
        if res.status_code() != 200 {
            return Err(unavailable());
        }
        let accepted = res.json::<bool>().await?;
        let ack = transact(&platform.state, move |db| {
            PlatformStore::new(db).complete_retry(&ticket, accepted, now())?;
            Ok(Value::Null)
        })
        .await?;
        if ack.status_code() != 200 {
            return Err(unavailable());
        }
    }
    wake_before(&platform.state, 500).await
}
pub(super) async fn languages(platform: &Platform) -> Result<()> {
    use edaya_platform::ports::LanguageQueue;
    let repo = PlatformStore::new(Driver(platform.state.storage().sql()));
    for _ in 0..8 {
        let Some((school, change)) = repo.pending_language().map_err(|_| unavailable())? else {
            return Ok(());
        };
        let req = SchoolRequest {
            school: school.clone(),
            principal: domain::Principal {
                subject: change.account_id.clone(),
                ..principal()?
            },
            actor: None,
            kind: None,
            year: None,
            policy: None,
            body: serde_json::to_value(&change)?,
            method: "POST".into(),
            path: "internal-language-copy".into(),
        };
        let stub = platform
            .env
            .durable_object("SCHOOLS")?
            .get_by_name(&Key::School(school.as_str().to_owned()).name())?;
        let res = internal(stub, serde_json::to_string(&req)?).await?;
        if res.status_code() != 200 {
            return Err(unavailable());
        }
        repo.acknowledged_language(&school, &change)
            .map_err(|_| unavailable())?;
    }
    wake_before(&platform.state, 500).await
}
