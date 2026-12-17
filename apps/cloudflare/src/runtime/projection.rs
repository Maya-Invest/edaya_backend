use super::*;
use edaya_application::{jobs::JobOutcome, projections::drain};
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
    let outcome = drain(
        4,
        || repo.changes(school).map_err(|_| unavailable()),
        async |batch| {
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
            Ok(())
        },
        async |batch, ()| repo.acknowledge(batch.through).map_err(|_| unavailable()),
    )
    .await?;
    if outcome == JobOutcome::Complete {
        return Ok(());
    }
    wake_before(state, 500).await
}
pub(super) async fn retries(platform: &Platform) -> Result<()> {
    let repo = PlatformStore::new(Driver(platform.state.storage().sql()));
    let outcome = drain(
        4,
        || edaya_platform::services::projections::next_retry(&repo).map_err(|_| unavailable()),
        async |(ticket, policy)| {
            let req = SchoolRequest {
                school: ticket.school.clone(),
                principal: principal()?,
                actor: None,
                kind: None,
                year: None,
                policy: Some(Box::new(policy.clone())),
                body: serde_json::to_value(ticket)?,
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
            res.json::<bool>().await
        },
        async |(ticket, _), accepted| {
            let ack = transact(&platform.state, move |db| {
                PlatformStore::new(db).complete_retry(&ticket, accepted, now())?;
                Ok(Value::Null)
            })
            .await?;
            if ack.status_code() != 200 {
                return Err(unavailable());
            }
            Ok(())
        },
    )
    .await?;
    if outcome == JobOutcome::Complete {
        return Ok(());
    }
    wake_before(&platform.state, 500).await
}
pub(super) async fn languages(platform: &Platform) -> Result<()> {
    use edaya_platform::ports::LanguageQueue;
    let repo = PlatformStore::new(Driver(platform.state.storage().sql()));
    let outcome = drain(
        8,
        || repo.pending_language().map_err(|_| unavailable()),
        async |entry| {
            let (school, change) = entry;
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
                body: serde_json::to_value(change)?,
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
            Ok(())
        },
        async |(school, change), ()| {
            repo.acknowledged_language(&school, &change)
                .map_err(|_| unavailable())
        },
    )
    .await?;
    if outcome == JobOutcome::Complete {
        return Ok(());
    }
    wake_before(&platform.state, 500).await
}
