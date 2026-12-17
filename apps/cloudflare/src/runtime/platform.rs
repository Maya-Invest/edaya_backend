//! Handle platform administration, school projections and platform alarms.

use super::*;
use edaya_application::platform as flow;

#[durable_object]
pub struct Platform {
    pub(super) state: State,
    schema_ready: bool,
    pub(super) env: Env,
    #[cfg(feature = "staging-seed")]
    pub(super) seeding: std::cell::Cell<bool>,
}

impl DurableObject for Platform {
    fn new(state: State, _env: Env) -> Self {
        let schema_ready = partition::init(&state, Owner::Platform);
        #[cfg(feature = "staging-seed")]
        let schema_ready = schema_ready
            && Driver(state.storage().sql())
                .execute(edaya_sqlite::demo::MARKERS, &[])
                .is_ok();
        Self {
            state,
            schema_ready,
            env: _env,
            #[cfg(feature = "staging-seed")]
            seeding: std::cell::Cell::new(false),
        }
    }
    async fn fetch(&self, mut req: Request) -> Result<Response> {
        if !self.schema_ready {
            return reply(Err(Error::Storage));
        }
        if self.state.id().name().as_deref() != Some(Key::Platform.name().as_str()) {
            return reply(Err(Error::Forbidden));
        }
        if req.path() == partition::PATH {
            return partition::fetch(&self.state, &self.env, Owner::Platform, req).await;
        }
        if req.path() == dispatch::DEFER {
            return dispatch::defer(&self.state, req).await;
        }
        if req.path() == dispatch::QUARANTINE {
            return dispatch::quarantine(&self.state, req).await;
        }
        if matches!(req.path().as_str(), dispatch::CLAIM | dispatch::RECOVER) {
            return dispatch::platform(self, req).await;
        }
        #[cfg(feature = "staging-seed")]
        if req.path() == "/demo" {
            return demo::run(self, req).await;
        }
        let input: PlatformRequest = req.json().await?;
        let operation = input.operation();
        let mail = providers::available(&self.env);
        if let Some(delay) = operation.recovery_ms(mail) {
            wake_before(&self.state, delay).await?;
        }
        if let Some(res) = link::claims(self, &input).await? {
            return Ok(res);
        }
        let secret = self
            .env
            .secret("EDAYA_INVITATION_SECRET")
            .ok()
            .map(|v| v.to_string());
        let audit = edaya_http::platform::audit_action(&input)
            .map(|action| (input.principal.subject.clone(), action));
        #[cfg(feature = "local-fixtures")]
        let fixtures = self
            .env
            .var("EDAYA_PLATFORM_FIXTURES")
            .ok()
            .map(|v| v.to_string());
        let bootstrap = self
            .env
            .secret("EDAYA_PLATFORM_BOOTSTRAP")
            .ok()
            .map(|v| v.to_string());
        use edaya_application::invitations::Claim;
        let claim = match input.path.as_str() {
            "internal-claim-accept" => match serde_json::from_value(input.body.clone()) {
                Ok(command) => Some(Claim::Accept(command)),
                Err(_) => return reply(Err(Error::Invalid("Invalid claim"))),
            },
            "internal-transfer-resume" => Some(Claim::Resume),
            _ => None,
        };

        let privileges =
            (input.path == "internal-account-privileges").then(|| input.principal.clone());
        let input = serde_json::to_value(input)?;
        let open = move |db: Driver| -> domain::Result<_> {
            #[cfg(feature = "local-fixtures")]
            if let Some(raw) = fixtures.as_deref()
                && db
                    .documents("SELECT doc FROM system_settings", &[])?
                    .is_empty()
            {
                let seed: edaya_sqlite::platform::InitialPlatform =
                    serde_json::from_str(raw).map_err(|_| Error::Storage)?;
                seed.initialize(&db)?;
            }
            edaya_sqlite::platform::bootstrap(&db, bootstrap.as_deref(), now())?;
            Ok(db)
        };
        if let Some(claim) = claim {
            return invitation::ownership(&self.env, &self.state, async move || {
                let result = access::commit(&self.state, &self.env, None, move |db| {
                    claim.begin(
                        &edaya_sqlite::platform::PlatformStore::new(open(db)?),
                        now(),
                    )
                })
                .await?;
                Ok(result?)
            })
            .await;
        }
        let outcome = access::commit(&self.state, &self.env, None, move |db| {
            let db = open(db)?;
            let input: PlatformRequest =
                serde_json::from_value(input.clone()).map_err(|_| Error::Storage)?;
            if input.path == "internal-bootstrap-verified" {
                edaya_sqlite::platform::bootstrap_verified(&db, &input.body.to_string(), now())?;
                return Ok(Value::Null);
            }
            let repo = edaya_sqlite::platform::PlatformStore::new(db);
            if matches!(
                input.path.as_str(),
                "internal-publish-invites" | "internal-locate-invites" | "internal-queued-invites"
            ) {
                return link::index(&repo, input);
            }
            if input.method == "POST"
                && (input
                    .path
                    .starts_with("/core/platform/creation-invitations/")
                    || matches!(
                        input.path.as_str(),
                        "internal-mail-claim" | "internal-mail-complete" | "internal-ownership"
                    ))
            {
                return edaya_http::invitation::dispatch(&repo, input, secret.as_deref(), now());
            }
            if matches!(
                input.path.as_str(),
                "internal-claim-review" | "internal-claim-contact"
            ) {
                let item = edaya_platform::services::onboarding::claims::review(
                    &repo,
                    input
                        .body
                        .as_str()
                        .ok_or(Error::Invalid("Missing invitation"))?,
                    input.path == "internal-claim-review",
                    now(),
                )?;
                return serde_json::to_value(item).map_err(|_| Error::Storage);
            }
            if input.path == "internal-account-candidates" {
                let subject = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let ids = edaya_school::ports::access::Directory::candidates(&repo, &subject)?;
                return serde_json::to_value(ids).map_err(|_| Error::Storage);
            }
            if input.path == "internal-project-revocation" {
                let event: edaya_platform::domain::operators::accounts::Event =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                edaya_platform::services::projections::revocation(
                    &repo,
                    &input.principal.subject,
                    &event,
                )?;
                return Ok(Value::Null);
            }
            if input.path == "internal-school-changes" {
                let batch = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                edaya_platform::services::projections::ingest(&repo, batch, now())?;
                return Ok(Value::Null);
            }
            if input.path == "internal-language-copy" {
                let change = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                edaya_platform::services::projections::language(
                    &repo,
                    &input.principal.subject,
                    change,
                )?;
                return Ok(Value::Null);
            }
            if input.path == "internal-account-privileges" {
                let check = edaya_platform::services::operators::privilege_check(
                    &repo,
                    &input.principal.subject,
                )?;
                return serde_json::to_value(check).map_err(|_| Error::Storage);
            }
            if input.path == "internal-teacher-codes" {
                return Ok(Value::Bool(
                    edaya_platform::services::policies::teacher_codes_enabled(&repo)?,
                ));
            }
            if matches!(
                input.path.as_str(),
                "internal-admission"
                    | "internal-publish-school"
                    | "internal-release-school"
                    | "internal-wizard-completed"
            ) {
                return edaya_http::onboarding::administration(&repo, input, now());
            }
            if input.path == "internal-school-policy" {
                let id = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let policy = edaya_platform::services::policies::published_policy(&repo, &id)?;
                return serde_json::to_value(policy).map_err(|_| Error::Storage);
            }
            if input.path == "/core/authorization/profiles" {
                let ids = edaya_school::services::candidate_schools(&repo, &input.principal)?;
                return serde_json::to_value(ids).map_err(|_| Error::Storage);
            }
            edaya_http::platform::dispatch(&repo, input, now())
        })
        .await?;
        let audit_store =
            edaya_sqlite::platform::PlatformStore::new(Driver(self.state.storage().sql()));
        let audit = flow::Audit {
            repo: &audit_store,
            action: audit,
            at: now(),
        };
        let completion = operation
            .complete(
                outcome,
                audit,
                mail,
                async |task| self.publish(task).await,
                async |delay| wake_before(&self.state, delay).await,
            )
            .await?;
        if completion.audit_failed {
            worker::console_error!("Administration failure audit unavailable");
        }
        let mut response = reply(completion.outcome)?;
        if let Some(p) = privileges
            && response.status_code() == 200
        {
            let check = response.json::<Option<Vec<SchoolId>>>().await?;
            return accounts::check_schools(&self.env, p, check).await;
        }
        Ok(response)
    }
    async fn alarm(&self) -> Result<Response> {
        if !partition::alarm(&self.state, &self.env).await? {
            return Response::empty();
        }
        flow::tick(
            async |task| self.publish(task).await,
            async |delay| wake_before(&self.state, delay).await,
        )
        .await?;
        Response::empty()
    }
}

impl Platform {
    async fn publish(&self, task: flow::Effect) -> Result<()> {
        match task {
            flow::Effect::Invitations => {
                dispatch::after_commit(&self.env, &self.state, None).await;
                Ok(())
            }
            flow::Effect::Signal => dispatch::signal(&self.env, &self.state, None).await,
            flow::Effect::Languages => projection::languages(self).await,
            flow::Effect::Retries => projection::retries(self).await,
        }
    }
}
