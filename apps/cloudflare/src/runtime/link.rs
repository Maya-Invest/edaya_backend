use super::*;
use domain::{
    Principal,
    onboarding::link::{Inbox, Route, SessionInvite},
};
use edaya_crypto::invitation::Security;
use edaya_platform::domain::operators::accounts::Identifier;
use edaya_sqlite::platform::PlatformStore;

pub(super) async fn publish(env: &Env, state: &State, id: &SchoolId) -> Result<()> {
    let repo = Store::open(Driver(state.storage().sql()), id).map_err(|_| error())?;
    let result = edaya_application::projections::drain(
        4,
        || {
            let rows = repo.unpublished_invites().map_err(|_| error())?;
            Ok((!rows.is_empty()).then_some(rows))
        },
        async |rows| {
            invitation::submit(
                env,
                "internal-publish-invites",
                serde_json::to_value((id, rows))?,
            )
            .await?;
            Ok(())
        },
        async |rows, ()| repo.confirm_invites(&rows).map_err(|_| error()),
    )
    .await?;
    if result == edaya_application::jobs::JobOutcome::Complete {
        return Ok(());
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
    let stub = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(id.as_str().to_owned()).name())?;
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
    let key = key.ok_or_else(error)?;
    let (id, invitation) = match flow::profile_target(&repo, || repo.invite_target(key, digest)) {
        Ok(Some(target)) => target,
        Ok(None) => return Ok(None),
        Err(Error::Storage) => return Err(error()),
        Err(e) => return Ok(Some(reply(Err(e))?)),
    };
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
            let active = flow::locate_active(repo, || {
                repo.invitation_schools(&contacts, id.as_deref(), now())
            })?;
            serde_json::to_value(active).map_err(|_| Error::Storage)
        }
        "internal-queued-invites" => {
            let queue = edaya_platform::services::policies::queued_invitations(repo, || {
                repo.queued_invites()
            })?;
            serde_json::to_value(queue).map_err(|_| Error::Storage)
        }
        _ => Err(Error::Missing),
    }
}

use super::remote::{Failure, Remote, checked, respond};
use edaya_application::invitations::{self as flow, Found};
struct Lookup<'a> {
    env: &'a Env,
    p: &'a Principal,
    secret: std::cell::OnceCell<String>,
}
impl flow::Invitations for Lookup<'_> {
    type Error = Failure;
    type Accepted = Response;
    async fn contacts(&self, p: &Principal) -> Remote<Vec<Identifier>> {
        let mut response = messaging::private_account(
            self.env,
            "contacts",
            &serde_json::json!({"subjectId":p.subject}),
        )
        .await?;
        if response.status_code() != 200 {
            return Err(Error::Storage.into());
        }
        Ok(response.json().await?)
    }
    fn vault(&self) -> Remote<impl edaya_school::ports::onboarding::Vault> {
        let key = self.env.secret("EDAYA_INVITATION_SECRET")?.to_string();
        Ok(Security(Some(self.secret.get_or_init(|| key))))
    }
    async fn locate(&self, contacts: Vec<String>, id: Option<&str>) -> Remote<Vec<SchoolId>> {
        Ok(invitation::submit(
            self.env,
            "internal-locate-invites",
            serde_json::to_value((contacts, id))?,
        )
        .await?
        .json()
        .await?)
    }
    async fn list(&self, id: SchoolId, data: &Inbox) -> Remote<Vec<SessionInvite>> {
        #[derive(Deserialize)]
        struct Page {
            invitations: Vec<SessionInvite>,
        }
        let response = school(
            self.env,
            id,
            "internal-profile-list",
            self.p.clone(),
            serde_json::to_value(data)?,
        )
        .await?;
        Ok(checked(response)?.json::<Page>().await?.invitations)
    }
    async fn accept(&self, id: SchoolId, data: &Inbox) -> Remote<Response> {
        Ok(school(
            self.env,
            id,
            "internal-profile-accept",
            self.p.clone(),
            serde_json::to_value(data)?,
        )
        .await?)
    }
}
pub(super) async fn inbox(
    env: &Env,
    request: &Request,
    principal: Principal,
    id: Option<String>,
) -> Result<Response> {
    let data = Inbox {
        id: id.clone(),
        addresses: vec![],
        actor: header(request, "X-Actor-Id").and_then(|s| ActorId::new(&s).ok()),
        selected: header(request, "X-School-Id").and_then(|s| SchoolId::new(&s).ok()),
        kind: header(request, "X-Actor-Kind")
            .and_then(|s| serde_json::from_value(Value::String(s)).ok()),
    };

    let host = Lookup {
        env,
        p: &principal,
        secret: Default::default(),
    };
    match flow::inbox(&host, &principal, data).await {
        Ok(Found::Accepted(r)) => Ok(r),
        Ok(Found::Missing) => Ok(Response::from_json(
            &serde_json::json!({"message":"Invitation not found"}),
        )?
        .with_status(404)),
        Ok(Found::Page(invitations)) => reply(Ok(serde_json::json!({"invitations":invitations}))),
        Err(e) => respond(Err(e)),
    }
}
pub(super) async fn deliver(env: &Env, tenant: SchoolId, id: String) -> Result<&'static str> {
    let system = Principal {
        subject: domain::SubjectId::new("profile-mail").map_err(|_| error())?,
        assurance: domain::Assurance::Verified,
        teacher_scope: None,
    };
    let mut work = school(
        env,
        tenant.clone(),
        "internal-profile-mail",
        system.clone(),
        Value::String(id.clone()),
    )
    .await?;
    if work.status_code() != 200 {
        return Err(error());
    }
    edaya_application::delivery::send_profile(
        &dispatch::Provider(env, None),
        id,
        work.json().await?,
        async |receipt| {
            let res = school(
                env,
                tenant,
                "internal-profile-complete",
                system,
                serde_json::to_value(receipt)?,
            )
            .await?;
            if res.status_code() != 200 {
                return Err(error());
            }
            Ok(())
        },
    )
    .await
}

// The caller must only supply a contact from a completed verification challenge.
pub(super) async fn eligible(env: &Env, contact: Value) -> Remote<Vec<SessionInvite>> {
    use flow::Invitations;
    let p = Principal {
        subject: domain::SubjectId::new("profile-eligibility").map_err(|_| error())?,
        assurance: domain::Assurance::Verified,
        teacher_scope: None,
    };
    let host = Lookup {
        env,
        p: &p,
        secret: Default::default(),
    };
    let i: Identifier = serde_json::from_value(
        serde_json::json!({"kind":contact["kind"],"value":contact["value"]}),
    )?;
    let key =
        edaya_school::services::onboarding::link::contact_key(&host.vault()?, i.kind, &i.value)?;
    let inbox = Inbox {
        id: None,
        addresses: vec![i],
        actor: None,
        selected: None,
        kind: None,
    };
    let mut found = vec![];
    for school in host.locate(vec![key], None).await? {
        found.extend(host.list(school, &inbox).await?);
    }
    Ok(found)
}
