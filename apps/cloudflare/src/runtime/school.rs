//! Run requests, background work and billing for one School Durable Object.

use super::*;
use edaya_school::ports::access::AccountLinks;

#[durable_object]
pub struct School {
    pub(super) state: State,
    schema_ready: bool,
    pub(super) env: Env,
}

impl DurableObject for School {
    fn new(state: State, _env: Env) -> Self {
        let db = Driver(state.storage().sql());
        let schema_ready = partition::init(&state, Owner::School)
            && partition::schema(&db, edaya_sqlite::partition::SCHOOL_PROJECTIONS).is_ok()
            && partition::schema(&db, edaya_sqlite::partition::WATCH).is_ok();
        #[cfg(feature = "staging-seed")]
        let schema_ready = schema_ready && db.execute(edaya_sqlite::demo::MARKERS, &[]).is_ok();
        Self {
            state,
            schema_ready,
            env: _env,
        }
    }
    async fn fetch(&self, mut req: Request) -> Result<Response> {
        if !self.schema_ready {
            return reply(Err(Error::Storage));
        }
        if req.path() == partition::PATH {
            return partition::fetch(&self.state, &self.env, Owner::School, req).await;
        }
        #[cfg(feature = "staging-seed")]
        if req.path() == "/demo" {
            return demo::school(self, req).await;
        }
        let mut input = req.json::<SchoolRequest>().await?;
        if self.state.id().name().as_deref()
            != Some(
                Key::School(input.school.as_str().to_owned())
                    .name()
                    .as_str(),
            )
        {
            return reply(Err(Error::Forbidden));
        }
        let ticket = if input.path != "internal-provision"
            && !matches!(
                input.path.as_str(),
                "/core/authorization/profiles"
                    | "internal-language-copy"
                    | "internal-school-privileges"
                    | "internal-account-linked"
                    | "internal-support-view"
                    | "internal-owner-apply"
                    | "internal-profile-review"
                    | "internal-profile-contact"
                    | "internal-profile-claim"
                    | "internal-profile-accept"
                    | "internal-profile-list"
                    | "internal-profile-mail"
                    | "internal-profile-complete"
            ) {
            let lease = access::get(&self.state, &self.env, Key::Platform, "policy").await?;
            input.policy = Some(serde_json::from_value(lease.payload)?);
            Some(lease.ticket)
        } else {
            None
        };
        #[cfg(feature = "local-fixtures")]
        let fixtures = self.env.var("EDAYA_FIXTURES").ok().map(|v| v.to_string());
        let secret = self
            .env
            .secret("EDAYA_INVITATION_SECRET")
            .ok()
            .map(|v| v.to_string());
        let email = providers::available(&self.env);
        let methods = notifications::methods(&self.env);
        let school = input.school.clone();
        let operation = input.operation();
        // Public annual commands with inconsistent routing hints reach the
        // primary only for their domain error. Never run a solver or commit
        // a successful command here, even if the directory changed in flight.
        if !operation.query
            && annual::accepts(&input.method, &input.path)
            && annual::direct(&input).is_none()
        {
            return reply(
                edaya_sqlite_do::transaction(&self.state, move |db| {
                    access::check(&db, ticket.as_ref().ok_or(Error::Forbidden)?)?;
                    let repo = Store::open(db, &input.school)?;
                    if edaya_http::timetable_generation::accepts(&input.method, &input.path) {
                        edaya_http::timetable_generation::prepare(&repo, input, now())?;
                    } else {
                        edaya_http::with_delivery(&repo, input, now(), None, methods)?;
                    }
                    Err(Error::Forbidden)
                })
                .await,
            );
        }
        if let Some(delay) = operation.recovery_ms(email) {
            wake_before(&self.state, delay).await?;
        }
        let wire = serde_json::to_value(&input)?;
        let response = access::guarded(&self.state, &self.env, move |db| {
            let input: SchoolRequest =
                serde_json::from_value(wire.clone()).map_err(|_| Error::Storage)?;
            let methods = domain::communications::DeliveryMethods {
                email: methods.email,
                business: methods.business.clone(),
                invitation: methods.invitation.clone(),
            };
            if let Some(t) = &ticket {
                access::check(&db, t)?;
            }
            #[cfg(feature = "local-fixtures")]
            initialize_fixture(&db, &input.school, fixtures.clone())?;
            if input.path == "internal-provision" {
                let repo = Store::for_setup(db, &input.school)?;
                return edaya_http::onboarding::setup(&repo, input, secret.as_deref(), email, now);
            }
            let repo = Store::open(db, &input.school)?;
            if input.path == "internal-language-copy" {
                let change = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                edaya_school::services::read_models::projections::language(
                    &repo,
                    &input.principal.subject,
                    change,
                )?;
                return Ok(Value::Null);
            }
            if input.path == "internal-operation-retry" {
                let policy = input.policy.as_deref().ok_or(Error::Forbidden)?;
                let ticket = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                return Ok(Value::Bool(
                    edaya_school::services::read_models::projections::retry(
                        &repo,
                        policy,
                        &ticket,
                        now(),
                    )?,
                ));
            }
            if input.path == "internal-teacher-eligible" {
                let scope: domain::TeacherScope =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let policy = input.policy.as_ref().ok_or(Error::Forbidden)?;
                return Ok(Value::Bool(
                    edaya_school::services::access::quick_code::eligible(
                        &repo,
                        policy,
                        &scope,
                        &input.principal.subject,
                    )?,
                ));
            }
            if input.path == "internal-owner-apply" {
                let plan = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let decision = edaya_school::services::onboarding::claims::apply(&repo, &plan)?;
                return serde_json::to_value(decision).map_err(|_| Error::Storage);
            }
            if input.path == "internal-support-view" {
                let permit = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let view = edaya_school::services::access::support::view(&repo, permit)?;
                return serde_json::to_value(view).map_err(|_| Error::Storage);
            }
            if input.path == "internal-school-privileges" {
                return Ok(Value::Bool(
                    edaya_school::services::access::session::school_privileged(
                        &repo,
                        &input.principal.subject,
                        now(),
                    )?,
                ));
            }
            if input.path == "internal-account-linked" {
                let target = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                return Ok(Value::Bool(repo.linked_account(&target)?));
            }
            if input.path.starts_with("internal-profile-") {
                return edaya_http::link::internal(&repo, input, secret.as_deref(), now());
            }
            let at = now();
            operation.on_primary(&repo, at, || {
                edaya_http::with_delivery(&repo, input, at, secret.as_deref(), methods)
            })
        })
        .await?;
        if response.status_code() == 200 {
            use edaya_application::school::Effect;
            operation
                .after_commit(email, async |effect| {
                    match effect {
                        Effect::WakeImport => self.state.storage().set_alarm(1_i64).await?,
                        Effect::Signal => {
                            dispatch::after_commit(&self.env, &self.state, Some(&school)).await
                        }
                        Effect::CheckProjection => {
                            if !Driver(self.state.storage().sql())
                                .documents(
                                    "SELECT 'change' AS doc FROM school_changes LIMIT 1",
                                    &[],
                                )
                                .is_ok_and(|v| v.is_empty())
                            {
                                wake_before(&self.state, 1000).await?;
                            }
                        }
                        Effect::PublishMembership => {
                            if projection::publish(&self.env, &self.state, &school)
                                .await
                                .is_err()
                            {
                                worker::console_error!("School membership projection pending");
                            }
                        }
                        Effect::PublishInvitations => {
                            if link::publish(&self.env, &self.state, &school)
                                .await
                                .is_err()
                            {
                                worker::console_error!("School invitation projection pending");
                            }
                        }
                    }
                    Ok::<_, worker::Error>(())
                })
                .await?;
        }
        Ok(response)
    }
    async fn alarm(&self) -> Result<Response> {
        if !partition::alarm(&self.state, &self.env).await? {
            return Response::empty();
        }
        let Some(Key::School(name)) = partition::key(&self.state) else {
            return reply(Err(Error::Forbidden));
        };
        let id =
            SchoolId::new(&name).map_err(|_| worker::Error::RustError("Missing school".into()))?;
        if Driver(self.state.storage().sql())
            .documents("SELECT school_id AS doc FROM school", &[])
            .is_ok_and(|v| v.is_empty())
        {
            return Response::empty();
        }
        use edaya_application::jobs::{SchoolTask::*, school_tick};
        let (env, state) = (&self.env, &self.state);
        school_tick(
            async |task| {
                match task {
                    Signal => dispatch::signal(env, state, Some(&id)).await?,
                    Materialize => {
                        let school = id.clone();
                        let result = transact(state, move |db| {
                            let repo = Store::open(db, &school)?;
                            edaya_school::services::notifications::materialize(&repo, now())?;
                            Ok(Value::Null)
                        })
                        .await?;
                        return Ok(result.status_code() != 200);
                    }
                    Imports => imports::advance(state, env, &id).await?,
                    Billing => return notify_billing(state, env, &id).await,
                    Documents => return documents::advance(env, state, &id).await,
                    ReclaimImports => imports::cleanup(state, env, &id).await?,
                    DisposeFiles => files::cleanup(env, state, &id).await?,
                    PublishSchool => projection::publish(env, state, &id).await?,
                    PublishInvites => link::publish(env, state, &id).await?,
                }
                Ok(false)
            },
            async |delay| wake_before(state, delay).await,
        )
        .await?;
        Response::empty()
    }
}

struct BillingWake<'a> {
    db: Driver,
    env: &'a Env,
    id: &'a SchoolId,
}
impl edaya_application::jobs::BillingWake for BillingWake<'_> {
    type Error = worker::Error;
    fn pending(&self) -> Result<Option<String>> {
        Ok(self
            .db
            .documents(
                "SELECT CAST(token AS TEXT) AS doc FROM object_jobs WHERE kind='billing'",
                &[],
            )
            .map_err(|_| dispatch::unavailable())?
            .pop())
    }
    async fn notify(&self) -> Result<bool> {
        Ok(partition::send(
            self.env,
            Key::SchoolFinance(self.id.as_str().to_owned()),
            partition::Command::WakeBilling,
        )
        .await?
        .status_code()
            == 200)
    }
    fn acknowledge(&self, token: &str) -> Result<()> {
        self.db
            .execute(
                "DELETE FROM object_jobs WHERE kind='billing' AND token=?",
                &[token],
            )
            .map_err(|_| dispatch::unavailable())
    }
}
async fn notify_billing(state: &State, env: &Env, id: &SchoolId) -> Result<bool> {
    let host = BillingWake {
        db: Driver(state.storage().sql()),
        env,
        id,
    };
    Ok(edaya_application::jobs::wake_billing(&host).await?
        == edaya_application::jobs::JobOutcome::Continue)
}

#[cfg(feature = "local-fixtures")]
pub(super) fn initialize_fixture(
    db: &Driver,
    school: &SchoolId,
    fixtures: Option<String>,
) -> domain::Result<()> {
    if let Some(raw) = fixtures
        && db
            .documents("SELECT school_id AS doc FROM school", &[])?
            .is_empty()
    {
        let schools: Vec<edaya_sqlite::InitialSchool> =
            serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
        if let Some(seed) = schools.iter().find(|s| s.school.id == *school) {
            seed.initialize(db)?;
        }
    }
    Ok(())
}
