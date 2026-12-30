//! Lease registration and invalidation on a validated owner.
use super::*;
use edaya_sqlite::partition::Ticket;

pub(super) enum Barrier {
    Fence(String),
    Release(String),
    Check,
}

impl Recipient {
    pub(super) async fn barrier(
        self,
        state: &State,
        scope: String,
        epoch: i64,
        action: Barrier,
    ) -> Result<Response> {
        self.local(state, move |_, repo| {
            match action {
                Barrier::Fence(operation) => repo.fence(&scope, epoch, &operation)?,
                Barrier::Release(operation) => repo.release(&scope, epoch, &operation)?,
                Barrier::Check => repo.authorize(&scope, epoch)?,
            }
            Ok(Value::Null)
        })
        .await
    }

    pub(super) async fn invalidate(
        self,
        state: &State,
        ticket: Ticket,
        drain: bool,
    ) -> Result<Response> {
        if matches!(self.0, Key::SchoolNotifications(_)) {
            return conversation::invalidate(state, ticket, drain).await;
        }
        self.local(state, move |_, repo| {
            if drain && repo.pending_changes()? {
                return Err(Error::Storage);
            }
            repo.invalidate(&ticket)?;
            Ok(Value::Null)
        })
        .await
    }

    pub(super) async fn subscribe(
        self,
        state: &State,
        env: &Env,
        target: Key,
        scope: String,
        initial: bool,
        versions: Value,
    ) -> Result<Response> {
        let bootstrap = env
            .secret("EDAYA_PLATFORM_BOOTSTRAP")
            .ok()
            .map(|s| s.to_string());
        #[cfg(feature = "local-fixtures")]
        let fixtures = env
            .var("EDAYA_PLATFORM_FIXTURES")
            .ok()
            .map(|s| s.to_string());
        #[cfg(feature = "local-fixtures")]
        let schools = env.var("EDAYA_FIXTURES").ok().map(|v| v.to_string());
        self.local(state, move |db, repo| {
            #[cfg(feature = "local-fixtures")]
            if let Key::School(id) = repo.key {
                school::initialize_fixture(db, &SchoolId::new(id)?, schools)?;
            }
            if repo.key == &Key::Platform {
                #[cfg(feature = "local-fixtures")]
                if let Some(raw) = fixtures
                    && db
                        .documents("SELECT doc FROM system_settings", &[])?
                        .is_empty()
                {
                    let seed: edaya_sqlite::platform::InitialPlatform =
                        serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
                    seed.initialize(db)?;
                }
                edaya_sqlite::platform::bootstrap(db, bootstrap.as_deref(), now())?;
            }
            access::subscribe(db, repo.key, &target, &scope, initial, &versions)
        })
        .await
    }
}
