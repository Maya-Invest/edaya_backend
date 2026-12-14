//! Handle platform administration, school projections and platform alarms.

use super::*;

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
        let db = Driver(state.storage().sql());
        let schema_ready = db.execute(edaya_sqlite::platform::SCHEMA, &[]).is_ok();
        #[cfg(feature = "staging-seed")]
        let schema_ready = schema_ready && db.execute(edaya_sqlite::demo::MARKERS, &[]).is_ok();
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
        if self.state.id().name().as_deref() != Some("platform") {
            return reply(Err(Error::Forbidden));
        }
        if req.path() == dispatch::QUARANTINE {
            return dispatch::quarantine(&self.state, req).await;
        }
        if matches!(
            req.path().as_str(),
            dispatch::CLAIM | dispatch::SLOT | dispatch::RECOVER
        ) {
            return dispatch::platform(self, req).await;
        }
        #[cfg(feature = "staging-seed")]
        if req.path() == "/demo" {
            return demo::run(self, req).await;
        }
        let input: PlatformRequest = req.json().await?;
        let invitations = input.method == "POST"
            && providers::available(&self.env)
            && (matches!(
                input.path.as_str(),
                "internal-publish-invites"
                    | "internal-mail-complete"
                    | "internal-ownership"
                    | "/core/platform/creation-invitations/issue"
                    | "/core/platform/creation-invitations/act"
            ));
        if invitations {
            wake_before(&self.state, 2000).await?;
        }
        if input.method == "POST"
            && (matches!(
                input.path.as_str(),
                "internal-language-copy"
                    | "internal-publish-invites"
                    | "internal-publish-school"
                    | "internal-claim-accept"
                    | "internal-transfer-resume"
            ) || input.path == "/core/platform/operations/retry"
                || input.path.starts_with("/core/platform/schools/"))
        {
            wake_before(&self.state, 200).await?;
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
        let transfer = matches!(
            input.path.as_str(),
            "internal-claim-accept" | "internal-transfer-resume"
        );
        let language_sync = input.path == "internal-language-copy";
        let privileges =
            (input.path == "internal-account-privileges").then(|| input.principal.clone());
        let mut response = transact(&self.state, move |db| {
            #[cfg(feature = "local-fixtures")]
            if let Some(raw) = fixtures
                && db
                    .documents("SELECT doc FROM system_settings", &[])?
                    .is_empty()
            {
                let seed: edaya_sqlite::platform::InitialPlatform =
                    serde_json::from_str(&raw).map_err(|_| Error::Storage)?;
                seed.initialize(&db)?;
            }
            edaya_sqlite::platform::bootstrap(&db, bootstrap.as_deref(), now())?;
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
            if transfer {
                let plan = if input.path == "internal-transfer-resume" {
                    edaya_platform::ports::onboarding::Claims::outstanding(&repo, None)?
                } else {
                    let cmd = serde_json::from_value(input.body)
                        .map_err(|_| Error::Invalid("Invalid claim"))?;
                    edaya_platform::services::onboarding::claims::accept(&repo, cmd, now())?
                };
                return serde_json::to_value(plan).map_err(|_| Error::Storage);
            }
            if input.path == "internal-account-candidates" {
                let subject = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let ids = edaya_school::ports::access::Directory::candidates(&repo, &subject)?;
                return serde_json::to_value(ids).map_err(|_| Error::Storage);
            }
            if input.path == "internal-project-revocation" {
                let event: edaya_platform::domain::operators::accounts::Event =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                if event.actor_id != input.principal.subject {
                    return Err(Error::Forbidden);
                }
                edaya_platform::ports::Ledger::project_revocation(&repo, &event)?;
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
            if input.path == "internal-notification-policy" {
                let account: domain::notifications::messaging::Account =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                if account.subject_id != input.principal.subject {
                    return Err(Error::Forbidden);
                }
                let policy = edaya_platform::services::capabilities(&repo, &account.school_id)?;
                let prefs = edaya_school::ports::notifications::Messaging::preferences(
                    repo.messaging(),
                    &account,
                )?;
                return serde_json::to_value((policy, prefs)).map_err(|_| Error::Storage);
            }
            if input.path == "internal-preferences" {
                let op = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let outcome = edaya_school::services::notifications::messaging::run(
                    repo.messaging(),
                    &input.principal.subject,
                    op,
                    now(),
                )?;
                return serde_json::to_value(outcome).map_err(|_| Error::Storage);
            }
            if input.path == "internal-teacher-codes" {
                return Ok(Value::Bool(
                    edaya_platform::ports::Policies::settings(&repo)?
                        .settings
                        .teacher_codes_enabled,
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
                let mut policy = edaya_platform::services::capabilities(&repo, &id)?;
                if edaya_platform::ports::onboarding::Admissions::reservation(
                    &repo,
                    None,
                    Some(&id),
                )?
                .is_some()
                {
                    policy.active = false;
                }
                return serde_json::to_value(policy).map_err(|_| Error::Storage);
            }
            if input.path == "/core/authorization/profiles" {
                let ids = edaya_school::services::candidate_schools(&repo, &input.principal)?;
                return serde_json::to_value(ids).map_err(|_| Error::Storage);
            }
            edaya_http::platform::dispatch(&repo, input, now())
        })
        .await?;
        if invitations && response.status_code() == 200 {
            dispatch::after_commit(&self.env, &self.state, None).await;
        }
        if language_sync
            && response.status_code() == 200
            && projection::languages(self).await.is_err()
        {
            wake_before(&self.state, 30000).await?;
        }
        if let Some(p) = privileges
            && response.status_code() == 200
        {
            let check = response.json::<Option<Vec<SchoolId>>>().await?;
            return accounts::check_schools(&self.env, p, check).await;
        }
        if transfer && response.status_code() == 200 {
            if let Some(plan) = response
                .json::<Option<domain::onboarding::claims::Transfer>>()
                .await?
            {
                return invitation::apply(&self.env, &self.state, plan).await;
            }
            return reply(Ok(Value::Null));
        }
        // Failures are recorded after the command transaction has rolled back.
        if let Some((subject, action)) = audit
            && response.status_code() >= 400
            && response.status_code() != 401
        {
            use edaya_platform::ports::Operators;
            let repo =
                edaya_sqlite::platform::PlatformStore::new(Driver(self.state.storage().sql()));
            if repo
                .log_attempt(&subject, action, response.status_code() == 403, now())
                .is_err()
            {
                worker::console_error!("Administration failure audit unavailable");
            }
        }
        Ok(response)
    }
    async fn alarm(&self) -> Result<Response> {
        dispatch::signal(&self.env, &self.state, None).await?;
        if projection::languages(self).await.is_err() {
            wake_before(&self.state, 30000).await?;
        }
        if projection::retries(self).await.is_err() {
            wake_before(&self.state, 30000).await?;
        }
        Response::empty()
    }
}
