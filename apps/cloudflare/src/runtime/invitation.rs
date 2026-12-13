use super::*;
use edaya_platform::domain::onboarding::invitation::{Delivery, Message, Receipt, Work};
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
    let stub = env.durable_object("PLATFORM")?.get_by_name("platform")?;
    let r = internal(stub, serde_json::to_string(&req)?).await?;
    if r.status_code() != 200 {
        return Err(worker::Error::RustError("Mail unavailable".into()));
    }
    Ok(r)
}
async fn send(env: &Env, message: &Message) -> Result<Delivery> {
    providers::invite(env, &serde_json::to_value(message)?).await?;
    Ok(Delivery::Sent)
}
pub(super) async fn drain(env: &Env) -> Result<()> {
    for _ in 0..15 {
        let mut response = submit(env, "internal-mail-claim", Value::Null).await?;
        let Some(Work {
            id,
            version,
            message,
        }) = response.json::<Option<Work>>().await?
        else {
            break;
        };
        let result = send(env, &message).await.unwrap_or(Delivery::Uncertain);
        let receipt = Receipt {
            key: message.idempotency_key,
            id,
            version,
            result,
        };
        submit(
            env,
            "internal-mail-complete",
            serde_json::to_value(receipt)?,
        )
        .await?;
    }
    Ok(())
}
pub(super) async fn resume(env: &Env) -> Result<()> {
    submit(env, "internal-transfer-resume", Value::Null).await?;
    Ok(())
}

pub(super) async fn apply(
    env: &Env,
    state: &State,
    plan: domain::onboarding::claims::Transfer,
) -> Result<Response> {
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
        body: serde_json::to_value(&plan)?,
    };
    let school = env
        .durable_object("SCHOOLS")?
        .get_by_name(plan.school.as_str())?;
    let mut receipt = internal(school, serde_json::to_string(&req)?).await?;
    if receipt.status_code() != 200 {
        return reply(Err(Error::Storage));
    }
    let decision = receipt
        .json::<domain::onboarding::claims::Decision>()
        .await?;
    let mut committed = transact(state, move |db| {
        let repo = edaya_sqlite::platform::PlatformStore::new(db);
        let outcome =
            edaya_platform::services::onboarding::claims::finalize(&repo, &plan, decision, now())?;
        serde_json::to_value(outcome).map_err(|_| Error::Storage)
    })
    .await?;
    if committed.status_code() != 200 {
        return Ok(committed);
    }
    let outcome = committed
        .json::<domain::onboarding::claims::Decision>()
        .await?;
    reply(outcome.check().map(|_| Value::Null))
}
