//! Durable background work runs at the same owner as foreground commands.
use super::*;
use edaya_school::{
    ports::finance::Finance,
    services::{assessments::grading, feedback, finance},
};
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
    let attempted = Rc::new(RefCell::new(None));
    let checkpoint = attempted.clone();
    let target = key.clone();
    let id = school.clone();
    let ticket = reference.ticket.clone();
    let guard = Driver(state.storage().sql());
    let result = edaya_sqlite_do::transaction(state, move |db| {
        access::check(&db, &ticket)?;
        let repo = Store::open(db, &id)?;
        let out = Partition::open(&guard, &target)?;
        out.start_changes()?;
        let at = now();
        let (more, due) = match target {
            Key::SchoolFinance(_) => {
                if let Some(run) = repo.next_run()? {
                    checkpoint.replace(Some(run.id));
                    (finance::advance(&repo, at)?, None)
                } else {
                    (false, None)
                }
            }
            Key::SchoolYear(..) => (grading::advance(&repo, at)?, feedback::advance(&repo, at)?),
            _ => return Err(Error::Forbidden),
        };
        edaya_school::services::notifications::materialize(&repo, at)?;
        out.publish_changes(at.timestamp_millis())?;
        Ok((more, due))
    })
    .await;
    match result {
        Ok((more, due)) => {
            if more {
                wake_before(state, 1000).await?
            }
            if let Some(deadline) = due {
                wake_before(state, (deadline - now().timestamp_millis()).max(1)).await?
            }
        }
        Err(_) => {
            wake_before(state, 1000).await?;
            if let Some(run) = attempted.take() {
                let guard = Driver(state.storage().sql());
                edaya_sqlite_do::transaction(state, move |db| {
                    access::check(&db, &reference.ticket)?;
                    let out = Partition::open(&guard, &key)?;
                    out.start_changes()?;
                    let at = now();
                    finance::mark_failed(&Store::open(db, &school)?, &run, at)?;
                    out.publish_changes(at.timestamp_millis())?;
                    Ok(())
                })
                .await
                .map_err(|_| dispatch::unavailable())?;
            } else {
                return Err(dispatch::unavailable());
            }
        }
    }
    partition::flush(state, env).await
}
