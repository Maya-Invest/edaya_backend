//! Run requests, background work and billing for one School Durable Object.

use super::*;
use edaya_school::ports::read_models::SchoolChanges;
use edaya_sqlite::SCHEMA;

#[durable_object]
pub struct School {
    pub(super) state: State,
    schema_ready: bool,
    pub(super) env: Env,
}

impl DurableObject for School {
    fn new(state: State, _env: Env) -> Self {
        let db = Driver(state.storage().sql());
        let schema_ready = db.execute(SCHEMA, &[]).is_ok();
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
        if req.path() == dispatch::QUARANTINE {
            return dispatch::quarantine(&self.state, req).await;
        }
        if matches!(req.path().as_str(), dispatch::CLAIM | dispatch::FINISH) {
            return notifications::handle(self, req).await;
        }
        #[cfg(feature = "staging-seed")]
        if req.path() == "/demo" {
            return demo::school(self, req).await;
        }
        let (input, commit) = if req.path() == timetable::COMMIT {
            // Avoid constructing a second object graph in JS for large schools.
            let batch: timetable::Commit = serde_json::from_slice(&req.bytes().await?)?;
            (batch.request, Some((batch.revision, batch.sessions)))
        } else {
            (req.json::<SchoolRequest>().await?, None)
        };
        if input.policy.is_none()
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
            )
        {
            return reply(Err(Error::Forbidden));
        }
        if self.state.id().name().as_deref() != Some(input.school.as_str()) {
            return reply(Err(Error::Forbidden));
        }
        #[cfg(feature = "local-fixtures")]
        let fixtures = self.env.var("EDAYA_FIXTURES").ok().map(|v| v.to_string());
        if req.path() == timetable::PREPARE {
            let snapshot = edaya_sqlite_do::transaction(&self.state, move |db| {
                #[cfg(feature = "local-fixtures")]
                initialize_fixture(&db, &input.school, fixtures)?;
                let repo = Store::open(db, &input.school)?;
                edaya_http::timetable_generation::prepare(&repo, input, now())
            })
            .await;
            return match snapshot {
                Ok(data) => Response::from_json(&data),
                Err(error) => reply(Err(error)),
            };
        }
        if edaya_http::timetable_generation::accepts(&input.method, &input.path) != commit.is_some()
        {
            return reply(Err(Error::Forbidden));
        }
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
        let importing = input.path == "/core/imports/confirm";
        let file_work = input.path.ends_with("-upload")
            || input.path.starts_with("internal-file-")
            || input.path.contains("student-photo")
            || input.path.contains("issuance-asset")
            || input.path.ends_with("teacher-signature");
        let dispatching = input.method != "GET"
            && input.path.starts_with("/core/")
            && !input.path.starts_with("/core/queries/")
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
        let response = transact(&self.state, move |db| {
            #[cfg(feature = "local-fixtures")]
            initialize_fixture(&db, &input.school, fixtures)?;
            if input.path == "internal-provision" {
                let repo = Store::for_setup(db, &input.school)?;
                return edaya_http::onboarding::setup(&repo, input, secret.as_deref(), email, now);
            }
            let repo = Store::open(db, &input.school)?;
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
            let result = if let Some((revision, sessions)) = commit {
                edaya_http::timetable_generation::commit(&repo, input, at, &revision, &sessions)?;
                Value::Null
            } else {
                edaya_http::with_delivery(&repo, input, at, secret.as_deref(), methods)?
            };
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
        let Some(name) = self.state.id().name() else {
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
        let retention = var(&self.env, "EDAYA_DELIVERY_DETAIL_DAYS")
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|n| *n > 0);
        let mut result = transact(&self.state, move |db| {
            let repo = Store::open(db, &school)?;
            let at = now();
            let grading = edaya_school::services::assessments::grading::advance(&repo, at)?;
            let feedback = edaya_school::services::feedback::advance(&repo, at)?;
            edaya_school::services::notifications::materialize(&repo, at)?;
            let more = if let Some(days) = retention {
                repo.expire_details(at - chrono::Duration::days(days.into()))?
            } else {
                false
            };
            Ok(serde_json::json!([grading || more, feedback]))
        })
        .await?;
        let (grades, feedback) = if result.status_code() == 200 {
            result.json::<(bool, Option<i64>)>().await?
        } else {
            (true, None)
        };
        if let Some(due) = feedback {
            wake_before(&self.state, (due - now().timestamp_millis()).max(1)).await?;
        }
        let importing = imports::advance(&self.state, &id).await?;
        let billing = advance_billing(&self.state, &id).await?;
        if documents::advance(&self.env, &self.state, &id).await? || grades || billing || importing
        {
            wake_before(&self.state, 1000).await?;
        }
        // Grading, feedback and documents can themselves create deliveries.
        dispatch::signal(&self.env, &self.state, Some(&id)).await?;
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

async fn advance_billing(state: &State, id: &SchoolId) -> Result<bool> {
    use edaya_school::{ports::finance::Finance, services::finance};
    let school = id.clone();
    let attempted = Rc::new(RefCell::new(None));
    let checkpoint = attempted.clone();
    let mut response = transact(state, move |db| {
        let repo = Store::open(db, &school)?;
        let Some(run) = repo.next_run()? else {
            return Ok(Value::Bool(false));
        };
        checkpoint.replace(Some(run.id));
        Ok(Value::Bool(finance::advance(&repo, now())?))
    })
    .await?;
    if response.status_code() == 200 {
        return response.json::<bool>().await;
    }
    let school = id.clone();
    if let Some(run) = attempted.take() {
        transact(state, move |db| {
            finance::mark_failed(&Store::open(db, &school)?, &run, now())?;
            Ok(Value::Null)
        })
        .await?;
    }
    Ok(true)
}

#[cfg(feature = "local-fixtures")]
fn initialize_fixture(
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
