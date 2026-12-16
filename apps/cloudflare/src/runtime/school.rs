//! Run requests, background work and billing for one School Durable Object.

use super::*;
use edaya_school::ports::read_models::SchoolChanges;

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
        let publishes = link::publishes(&input.path);
        let linking = input.path == "/core/commands/link-actor-subject";
        let grading = matches!(
            input.path.as_str(),
            "/core/commands/configure-grading" | "/core/commands/retry-grading"
        );
        let documents = input.path == "internal-operation-retry"
            || matches!(
                input.path.as_str(),
                "/core/commands/request-document-issuance"
                    | "/core/commands/publish-report-comment-correction"
                    | "/core/commands/publish-report-card-result"
                    | "/core/commands/request-document-issuance-batch"
                    | "/core/commands/retry-document-issuance"
                    | "/core/commands/correct-document-issuance"
            );
        let feedback = input.path.starts_with("/core/commands/")
            && input.path.ends_with("-family-feedback-campaign");
        let billing = input.path.ends_with("-catalog-service")
            || input.path.ends_with("-academic-year-profile")
            || matches!(
                input.path.as_str(),
                "/core/commands/enroll-student"
                    | "/core/commands/close-enrollment"
                    | "/core/commands/promote-student"
                    | "/core/commands/transfer-student"
                    | "/core/commands/graduate-student"
                    | "/core/commands/retry-auto-billing"
            );
        let importing = matches!(
            input.path.as_str(),
            "/core/imports/confirm" | "internal-import-authorization"
        );
        let file_work = input.path.ends_with("-upload")
            || input.path.starts_with("internal-file-")
            || input.path.contains("student-photo")
            || input.path.contains("issuance-asset")
            || input.path.ends_with("teacher-signature");
        let dispatching = input.method != "GET"
            && input.path.starts_with("/core/")
            && !input.path.starts_with("/core/queries/")
            // Editing a profile produces no delivery. Invalidating the
            // readers is sufficient. Do not immediately rewarm notifications.
            && !matches!(input.path.as_str(), "/core/commands/update-teacher-self-profile" | "/core/commands/update-teacher-profile")
            && email;
        if importing
            || documents
            || grading
            || publishes
            || linking
            || feedback
            || billing
            || dispatching
            || file_work
        {
            wake_before(
                &self.state,
                if documents || importing || dispatching {
                    200
                } else if grading || feedback || billing {
                    2000
                } else {
                    30000
                },
            )
            .await?;
        }
        let usage =
            input.path.starts_with("/core/") && input.path != "/core/authorization/profiles";
        let guard = Driver(self.state.storage().sql());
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
            if let Some(scope) = &input.principal.teacher_scope
                && annual::accepts(&input.method, &input.path)
                && !edaya_school::services::access::quick_code::eligible(
                    &repo,
                    input.policy.as_deref().ok_or(Error::Forbidden)?,
                    scope,
                    &input.principal.subject,
                )?
            {
                return Err(Error::Unauthorized);
            }
            if input.path == "internal-language-copy" {
                // Directory entries are hints. Never write an account choice into an unrelated school.
                if !edaya_school::ports::access::Profiles::profiles(
                    &repo,
                    &input.principal.subject,
                )?
                .is_empty()
                {
                    let change = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                    edaya_school::services::read_models::projections::language(
                        &repo,
                        &input.principal.subject,
                        change,
                    )?;
                }
                return Ok(Value::Null);
            }
            if input.path == "internal-operation-retry" {
                if input
                    .policy
                    .is_none_or(|p| !p.active || p.school_id != input.school)
                {
                    return Err(Error::Forbidden);
                }
                let ticket = serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                return Ok(Value::Bool(
                    edaya_school::services::read_models::projections::retry(&repo, &ticket, now())?,
                ));
            }
            if input.path == "internal-teacher-eligible" {
                let scope: domain::TeacherScope =
                    serde_json::from_value(input.body).map_err(|_| Error::Storage)?;
                let policy = input.policy.as_ref().ok_or(Error::Forbidden)?;
                if scope.school_id != input.school {
                    return Err(Error::Forbidden);
                }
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
            let result = edaya_http::with_delivery(&repo, input, at, secret.as_deref(), methods)?;
            if wire["path"] == "internal-import-authorization"
                || wire["path"] == "internal-import-parsed"
            {
                let key = Key::School(wire["school"].as_str().ok_or(Error::Storage)?.to_owned());
                let uploads = edaya_sqlite::partition::Partition::open(&guard, &key)?;
                let body = &wire["body"];
                if wire["path"] == "internal-import-authorization" {
                    uploads.reserve_import(
                        body["batchId"].as_str().ok_or(Error::Storage)?,
                        result.as_str().ok_or(Error::Storage)?,
                        at.timestamp_millis(),
                    )?;
                } else if result["id"] == body["revisionId"] {
                    uploads.finish_import(
                        body["input"]["batchId"].as_str().ok_or(Error::Storage)?,
                        result["id"].as_str().ok_or(Error::Storage)?,
                    )?;
                }
            }
            if usage {
                repo.seen(at)?;
            }
            Ok(result)
        })
        .await?;
        if dispatching && response.status_code() == 200 {
            dispatch::after_commit(&self.env, &self.state, Some(&school)).await;
        }
        if usage
            && response.status_code() == 200
            && !Driver(self.state.storage().sql())
                .documents("SELECT 'change' AS doc FROM school_changes LIMIT 1", &[])
                .is_ok_and(|v| v.is_empty())
        {
            wake_before(&self.state, 1000).await?;
        }
        if linking
            && response.status_code() == 200
            && projection::publish(&self.env, &self.state, &school)
                .await
                .is_err()
        {
            worker::console_error!("School membership projection pending");
        }
        if publishes
            && response.status_code() == 200
            && link::publish(&self.env, &self.state, &school)
                .await
                .is_err()
        {
            worker::console_error!("School invitation projection pending");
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
        // Publish due reminders, retries and abandoned work before slower maintenance.
        dispatch::signal(&self.env, &self.state, Some(&id)).await?;
        let school = id.clone();
        let result = transact(&self.state, move |db| {
            let repo = Store::open(db, &school)?;
            let at = now();
            edaya_school::services::notifications::materialize(&repo, at)?;
            Ok(Value::Null)
        })
        .await?;
        let cleanup = result.status_code() != 200;
        let importing = imports::advance(&self.state, &self.env, &id).await?;
        let billing = notify_billing(&self.state, &self.env, &id).await?;
        if documents::advance(&self.env, &self.state, &id).await? || cleanup || billing || importing
        {
            wake_before(&self.state, 1000).await?;
        }
        // Grading, feedback and documents can themselves create deliveries.
        dispatch::signal(&self.env, &self.state, Some(&id)).await?;
        if imports::cleanup(&self.state, &self.env, &id).await.is_err() {
            wake_before(&self.state, 60000).await?;
        }
        if files::cleanup(&self.env, &self.state, &id).await.is_err() {
            wake_before(&self.state, 60000).await?;
        }
        if projection::publish(&self.env, &self.state, &id)
            .await
            .is_err()
        {
            wake_before(&self.state, 30000).await?;
        }
        if link::publish(&self.env, &self.state, &id).await.is_err() {
            wake_before(&self.state, 60000).await?;
        }
        Response::empty()
    }
}

// A placement and its pending runs commit together. Keep the wake durable
// until Finance has an alarm, even if a new placement arrives during the RPC.
async fn notify_billing(state: &State, env: &Env, id: &SchoolId) -> Result<bool> {
    let db = Driver(state.storage().sql());
    if let Some(token) = db
        .documents(
            "SELECT CAST(token AS TEXT) AS doc FROM object_jobs WHERE kind='billing'",
            &[],
        )
        .map_err(|_| dispatch::unavailable())?
        .pop()
    {
        let response = partition::send(
            env,
            Key::SchoolFinance(id.as_str().to_owned()),
            partition::Command::WakeBilling,
        )
        .await?;
        if response.status_code() != 200 {
            return Ok(true);
        }
        db.execute(
            "DELETE FROM object_jobs WHERE kind='billing' AND token=?",
            &[&token],
        )
        .map_err(|_| dispatch::unavailable())?;
    }
    Ok(false)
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
