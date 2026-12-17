use super::*;
use edaya_platform::domain::onboarding::invitation::Work;
pub(super) async fn submit(env: &Env, path: &str, body: Value) -> Result<Response> {
    let principal = domain::Principal {
        subject: domain::SubjectId::new("administration-mail")
            .map_err(|_| worker::Error::RustError("Mail principal".into()))?,
        assurance: domain::Assurance::Verified,
        teacher_scope: None,
    };
    let req = PlatformRequest {
        method: "POST".into(),
        path: path.into(),
        principal,
        body,
    };
    let stub = env
        .durable_object("PLATFORM")?
        .get_by_name(&Key::Platform.name())?;
    let r = internal(stub, serde_json::to_string(&req)?).await?;
    if r.status_code() != 200 {
        return Err(worker::Error::RustError("Mail unavailable".into()));
    }
    Ok(r)
}
pub(super) async fn deliver(env: &Env, work: Work) -> Result<&'static str> {
    edaya_application::delivery::send_administration(
        &dispatch::Provider(env, None),
        work,
        async |receipt| {
            submit(
                env,
                "internal-mail-complete",
                serde_json::to_value(receipt)?,
            )
            .await?;
            Ok(())
        },
    )
    .await
}
pub(super) async fn resume(env: &Env) -> Result<()> {
    submit(env, "internal-transfer-resume", Value::Null).await?;
    Ok(())
}

use super::remote::{Failure, Remote, checked, respond};
use domain::onboarding::claims::{Decision, Transfer};
struct Ownership<'a> {
    env: &'a Env,
    state: &'a State,
}
impl edaya_application::invitations::Ownership for Ownership<'_> {
    type Error = Failure;
    async fn apply(&self, plan: &Transfer) -> Remote<Decision> {
        let env = self.env;
        let req = SchoolRequest {
            method: "POST".into(),
            path: "internal-owner-apply".into(),
            policy: None,
            year: None,
            actor: None,
            kind: None,
            school: plan.school.clone(),
            principal: domain::Principal {
                subject: plan.command.subject_id.clone(),
                assurance: domain::Assurance::Verified,
                teacher_scope: None,
            },
            body: serde_json::to_value(plan)?,
        };
        let school = env
            .durable_object("SCHOOLS")?
            .get_by_name(&Key::School(plan.school.as_str().to_owned()).name())?;
        let mut receipt = internal(school, serde_json::to_string(&req)?).await?;

        if receipt.status_code() != 200 {
            return Err(Error::Storage.into());
        }
        Ok(receipt.json().await?)
    }
    async fn finalize(&self, plan: Transfer, decision: Decision) -> Remote<Decision> {
        let committed = access::guarded(self.state, self.env, move |db| {
            let repo = edaya_sqlite::platform::PlatformStore::new(db);
            let outcome = edaya_platform::services::onboarding::claims::finalize(
                &repo,
                &plan,
                decision,
                now(),
            )?;
            serde_json::to_value(outcome).map_err(|_| Error::Storage)
        })
        .await?;
        Ok(checked(committed)?.json().await?)
    }
}
pub(super) async fn ownership(
    env: &Env,
    state: &State,
    begin: impl AsyncFnOnce() -> Remote<Option<Transfer>>,
) -> Result<Response> {
    match edaya_application::invitations::ownership(&Ownership { env, state }, begin).await {
        Ok(()) => reply(Ok(Value::Null)),
        Err(e) => respond(Err(e)),
    }
}
