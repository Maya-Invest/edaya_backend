//! Durable background work runs at the same owner as foreground commands.
use super::*;
use edaya_application::jobs::{self, OwnerJob};
use edaya_sqlite::partition::Partition;

pub(super) async fn advance(state: &State, env: &Env, key: Key) -> Result<()> {
    let Some(name) = key.school() else {
        return Err(dispatch::unavailable());
    };
    let school = SchoolId::new(name).map_err(|_| dispatch::unavailable())?;
    // Infrastructure-only RPCs must not create a school or start business jobs.
    let db = Driver(state.storage().sql());
    if matches!(key, Key::SchoolYear(..))
        && !Partition::open(&db, &key)
            .and_then(|p| p.initialized())
            .map_err(|_| dispatch::unavailable())?
    {
        return Ok(());
    }
    let reference = access::get(state, env, Key::School(name.into()), "school").await?;
    let job = match key {
        Key::SchoolFinance(_) => OwnerJob::Finance,
        Key::SchoolYear(..) => OwnerJob::Academic,
        _ => return Err(dispatch::unavailable()),
    };
    let target = key.clone();
    let id = school.clone();
    let ticket = reference.ticket.clone();
    jobs::run_owner(
        job,
        async move |step| {
            let guard = Driver(state.storage().sql());
            edaya_sqlite_do::transaction(state, move |db| {
                access::check(&db, &ticket)?;
                let repo = Store::open(db, &id)?;
                let out = Partition::open(&guard, &target)?;
                out.start_changes()?;
                let at = now();
                let outcomes = step.execute(&repo, at)?;
                out.publish_changes(at.timestamp_millis())?;
                Ok(outcomes)
            })
            .await
            .map_err(|_| dispatch::unavailable())
        },
        async move |failed| {
            let guard = Driver(state.storage().sql());
            edaya_sqlite_do::transaction(state, move |db| {
                access::check(&db, &reference.ticket)?;
                let out = Partition::open(&guard, &key)?;
                out.start_changes()?;
                let at = now();
                failed.record(&Store::open(db, &school)?, at)?;
                out.publish_changes(at.timestamp_millis())?;
                Ok(())
            })
            .await
            .map_err(|_| dispatch::unavailable())
        },
        now,
        async |delay| wake_before(state, delay).await,
    )
    .await?;
    partition::flush(state, env).await
}
