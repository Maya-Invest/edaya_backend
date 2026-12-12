use super::*;
use domain::{
    Principal,
    accounts::Identifier,
    link::{Completion, Delivery, Inbox, Mail, Route, SessionInvite},
};
use edaya_http::invitation::Security;
use edaya_sqlite::platform::PlatformStore;

pub(super) fn publishes(path: &str) -> bool {
    matches!(
        path,
        "internal-provision"
            | "/core/onboarding/invite-staff-members"
            | "/core/commands/register-guardian"
            | "/core/commands/register-teacher"
            | "/core/commands/register-staff-member"
            | "/core/commands/send-account-invitation"
            | "/core/commands/resend-account-invitation"
            | "/core/commands/revoke-account-invitation"
            | "internal-profile-accept"
            | "internal-profile-claim"
            | "internal-profile-mail"
            | "internal-profile-complete"
    )
}

pub(super) async fn publish(env: &Env, state: &State, id: &SchoolId) -> Result<()> {
    let repo = Store::open(Driver(state.storage().sql()), id).map_err(|_| error())?;
    for _ in 0..4 {
        let rows = repo.unpublished_invites().map_err(|_| error())?;
        if rows.is_empty() {
            return Ok(());
        }
        invitation::submit(
            env,
            "internal-publish-invites",
            serde_json::to_value((id, &rows))?,
        )
        .await?;
        repo.confirm_invites(&rows).map_err(|_| error())?;
    }
    wake_before(state, 3000).await
}
fn error() -> worker::Error {
    worker::Error::RustError("Invitation routing failed".into())
}
async fn school(
    env: &Env,
    id: SchoolId,
    path: &str,
    principal: Principal,
    body: Value,
) -> Result<Response> {
    let stub = env.durable_object("SCHOOLS")?.get_by_name(id.as_str())?;
    let req = SchoolRequest {
        method: "POST".into(),
        school: id,
        path: path.into(),
        principal,
        body,
        kind: None,
        actor: None,
        policy: None,
        year: None,
    };
    internal(stub, serde_json::to_string(&req)?).await
}

pub(super) async fn claims(
    platform: &Platform,
    input: &PlatformRequest,
) -> Result<Option<Response>> {
    let (path, key, digest) = match input.path.as_str() {
        "internal-claim-review" => ("internal-profile-review", input.body.as_str(), true),
        "internal-claim-contact" => ("internal-profile-contact", input.body.as_str(), false),
        "internal-claim-accept" => ("internal-profile-claim", input.body["id"].as_str(), false),
        _ => return Ok(None),
    };
    let repo = PlatformStore::new(Driver(platform.state.storage().sql()));
    let Some((id, invitation)) = repo
        .invite_target(key.ok_or_else(error)?, digest)
        .map_err(|_| error())?
    else {
        return Ok(None);
    };
    let policy = edaya_application::platform::capabilities(&repo, &id).map_err(|_| error())?;
    if !policy.active {
        return Ok(Some(reply(Err(Error::Conflict(
            "SCHOOL_SUSPENDED",
            "School access is suspended".into(),
        )))?));
    }
    let body = if path == "internal-profile-claim" {
        input.body.clone()
    } else {
        Value::String(invitation)
    };
    Ok(Some(
        school(&platform.env, id, path, input.principal.clone(), body).await?,
    ))
}
pub(super) fn index(repo: &PlatformStore<Driver>, input: PlatformRequest) -> domain::Result<Value> {
    let bad = |_| Error::Invalid("Invalid invitation projection");
    match input.path.as_str() {
        "internal-publish-invites" => {
            let (id, rows): (SchoolId, Vec<Route>) =
                serde_json::from_value(input.body).map_err(bad)?;
            repo.publish_invites(&id, &rows)?;
            Ok(Value::Null)
        }
        "internal-locate-invites" => {
            let (contacts, id): (Vec<String>, Option<String>) =
                serde_json::from_value(input.body).map_err(bad)?;
            let schools = repo.invitation_schools(&contacts, id.as_deref(), now())?;
            let mut active = vec![];
            for school in schools {
                if edaya_application::platform::capabilities(repo, &school)?.active {
                    active.push(school)
                }
            }
            serde_json::to_value(active).map_err(|_| Error::Storage)
        }
        "internal-queued-invites" => {
            if !edaya_application::platform::Administration::settings(repo)?
                .settings
                .account_invitations_enabled
            {
                return Ok(serde_json::json!([]));
            }
            serde_json::to_value(repo.queued_invites()?).map_err(|_| Error::Storage)
        }
        _ => Err(Error::Missing),
    }
}

pub(super) async fn inbox(
    env: &Env,
    request: &Request,
    principal: Principal,
    id: Option<String>,
) -> Result<Response> {
    if principal.teacher_scope.is_some() {
        return reply(Err(Error::Forbidden));
    }
    let mut directory = messaging::private_account(
        env,
        "contacts",
        &serde_json::json!({"subjectId":principal.subject}),
    )
    .await?;
    if directory.status_code() != 200 {
        return reply(Err(Error::Storage));
    }
    let addresses = directory.json::<Vec<Identifier>>().await?;
    let secret = env.secret("EDAYA_INVITATION_SECRET")?.to_string();
    let vault = Security(Some(&secret));
    let mut contacts = Vec::new();
    for a in &addresses {
        if let Some(normal) = domain::link::normalize(a.kind, &a.value) {
            contacts.push(
                edaya_application::link::contact_key(&vault, a.kind, &normal)
                    .map_err(|_| error())?,
            )
        }
    }
    let mut locations = invitation::submit(
        env,
        "internal-locate-invites",
        serde_json::to_value((&contacts, &id))?,
    )
    .await?;
    let path = if id.is_some() {
        "internal-profile-accept"
    } else {
        "internal-profile-list"
    };
    let mut invitations = vec![];
    let data = Inbox {
        id: id.clone(),
        addresses,
        actor: header(request, "X-Actor-Id").and_then(|s| ActorId::new(&s).ok()),
        selected: header(request, "X-School-Id").and_then(|s| SchoolId::new(&s).ok()),
        kind: header(request, "X-Actor-Kind")
            .and_then(|s| serde_json::from_value(Value::String(s)).ok()),
    };
    for tenant in locations.json::<Vec<SchoolId>>().await? {
        let mut response = school(
            env,
            tenant,
            path,
            principal.clone(),
            serde_json::to_value(&data)?,
        )
        .await?;
        if id.is_some() || response.status_code() != 200 {
            return Ok(response);
        }
        #[derive(Deserialize)]
        struct Page {
            invitations: Vec<SessionInvite>,
        }
        invitations.extend(response.json::<Page>().await?.invitations);
    }
    if id.is_some() {
        return Ok(
            Response::from_json(&serde_json::json!({"message":"Invitation not found"}))?
                .with_status(404),
        );
    }
    reply(Ok(serde_json::json!({"invitations":invitations})))
}

pub(super) async fn drain(env: &Env) -> Result<()> {
    let mut queued = invitation::submit(env, "internal-queued-invites", Value::Null).await?;
    let system = Principal {
        subject: domain::SubjectId::new("profile-mail").map_err(|_| error())?,
        assurance: domain::Assurance::Verified,
        teacher_scope: None,
    };
    for (tenant, id) in queued.json::<Vec<(SchoolId, String)>>().await? {
        let mut work = school(
            env,
            tenant.clone(),
            "internal-profile-mail",
            system.clone(),
            Value::String(id.clone()),
        )
        .await?;
        if work.status_code() != 200 {
            continue;
        }
        let Some(mail) = work.json::<Option<Mail>>().await? else {
            continue;
        };
        let result = send(env, mail).await.unwrap_or(Delivery::Uncertain);
        let res = school(
            env,
            tenant,
            "internal-profile-complete",
            system.clone(),
            serde_json::to_value(Completion { id, result })?,
        )
        .await?;
        if res.status_code() != 200 {
            return Err(error());
        }
    }
    Ok(())
}
async fn send(env: &Env, mail: Mail) -> Result<Delivery> {
    #[cfg(feature = "local-fixtures")]
    if env.durable_object("IDENTITY_DB").is_err() {
        return reference(env, mail).await;
    }
    providers::invite(env, &serde_json::to_value(mail)?).await?;
    Ok(Delivery::Submitted)
}
#[cfg(feature = "local-fixtures")]
async fn reference(env: &Env, mail: Mail) -> Result<Delivery> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(serde_json::to_string(&mail)?.into()));
    let mut req = Request::new_with_init("https://mail.internal/invite", &init)?;
    req.headers_mut()?.set("Content-Type", "application/json")?;
    let mut res = env.service("PROFILE_MAIL")?.fetch_request(req).await?;
    if res.status_code() == 200 {
        return res.json().await;
    }
    Ok(Delivery::Uncertain)
}
