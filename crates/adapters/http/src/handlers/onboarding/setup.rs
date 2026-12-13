use crate::SchoolRequest;
use crate::handlers::platform::{self, integration};
use crate::request::body;
use crate::response::render;
use edaya_platform::{
    domain::onboarding::{Application, Publication},
    ports::onboarding::Admissions,
    services::{
        capabilities,
        onboarding::{Applicant, admit, publish},
    },
};
use edaya_school::domain::onboarding::{curriculum::Dataset, *};
use edaya_school::domain::{Error, Instant, Result, SchoolId};
use edaya_school::{ports::onboarding::Setup, services::onboarding as service};
use percent_encoding::percent_decode_str;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const CATALOG: &str = include_str!("../../../../../../data/catalogs/onboarding.json");
fn published() -> Result<Value> {
    serde_json::from_str(CATALOG).map_err(|_| Error::Storage)
}

fn unknown() -> Error {
    Error::Conflict(
        "UNKNOWN_ONBOARDING_DATASET",
        "Unknown onboarding dataset".into(),
    )
}

pub fn catalog(path: &str, input: Value) -> Result<Value> {
    let country = input.get("country").and_then(Value::as_str);
    let mut data = published()?;
    match path {
        "/core/onboarding/datasets" => {
            let choices = if country.is_none_or(ci) {
                data["choices"].take()
            } else {
                json!([])
            };
            Ok(json!({"datasets":choices}))
        }
        "/core/onboarding/structure-templates" => {
            let value = country.unwrap_or_default().trim().to_lowercase();
            if ci(&value) || value.contains("ivoire") {
                Ok(json!({"countryCode":"CI","templates":data["templates"].take()}))
            } else {
                Ok(json!({"countryCode":"FR","templates":[]}))
            }
        }
        _ => {
            let (id, version) = path
                .strip_prefix("/core/onboarding/datasets/")
                .and_then(|v| v.split_once('/'))
                .filter(|(i, v)| !i.is_empty() && !v.is_empty() && !v.contains('/'))
                .ok_or(Error::Missing)?;
            let ds = data["dataset"].take();
            if ds["id"] != percent_decode_str(id).decode_utf8_lossy().as_ref()
                || ds["version"] != percent_decode_str(version).decode_utf8_lossy().as_ref()
            {
                return Err(unknown());
            }
            Ok(ds)
        }
    }
}

fn selection(
    input: &Value,
) -> Result<(
    edaya_school::domain::onboarding::curriculum::Selection,
    Dataset,
)> {
    if input.get("templateSnapshots").is_some()
        || input.get("dataset").is_some() && input.get("datasetSnapshot").is_some()
    {
        return Err(Error::Invalid("Supply one canonical dataset"));
    }
    let dataset = if let Some(snapshot) = input.get("datasetSnapshot") {
        body::<Dataset>(snapshot.clone())?
    } else {
        let ds = published()?["dataset"].take();
        if let Some(reference) = input.get("dataset") {
            let id = reference["id"]
                .as_str()
                .ok_or(Error::Invalid("Missing dataset id"))?
                .trim();
            let version = reference["version"]
                .as_str()
                .ok_or(Error::Invalid("Missing dataset version"))?;
            if id.is_empty()
                || version.split('.').count() != 3
                || version.split('.').any(|s| s.parse::<u32>().is_err())
            {
                return Err(Error::Invalid("Invalid dataset reference"));
            }
            if ds["id"] != id || ds["version"] != version {
                return Err(unknown());
            }
        }
        body(ds)?
    };
    dataset.validate()?;
    let levels: edaya_school::domain::onboarding::curriculum::Selection =
        body(json!({"templates":input["templates"],"levels":input["levels"]}))?;
    dataset.resolve(&levels)?;
    Ok((levels, dataset))
}

fn roles() -> Result<Roles> {
    serde_json::from_value(published()?["roles"].take()).map_err(|_| Error::Storage)
}

#[derive(Serialize, Deserialize)]
pub struct Submission {
    pub command: Command,
    pub snapshot: Option<Dataset>,
    pub digest: String,
}

pub fn submission(path: &str, input: Value) -> Result<Submission> {
    let (mut command, dataset, snapshot) = match path {
        "/core/onboarding/register-school" => (
            Command {
                registration: body(input)?,
                draft: None,
            },
            None,
            false,
        ),
        "/core/onboarding/provision" => {
            let q = &input["school"];
            let mut registration: Registration = body(q.clone())?;
            let id: SchoolId = body(input["schoolId"].clone())?;
            let request: String = body(input["requestId"].clone())?;
            if [&request, id.as_str()].iter().any(|id| {
                !crate::request::uuid_format(id)
                    || !matches!(id.as_bytes()[14], b'1'..=b'8')
                    || !matches!(
                        id.as_bytes()[19].to_ascii_lowercase(),
                        b'8' | b'9' | b'a' | b'b'
                    )
            }) {
                return Err(Error::Invalid("Invalid school or request identity"));
            }
            registration.id = Some(id);
            registration.creation_invitation_id = body(input["creationInvitationId"].clone())?;
            registration.owner_identifier = body(input["ownerIdentifier"].clone())?;
            registration.owner_staff_id = None;
            registration.owner_email = None;
            registration.owner_first_name = None;
            registration.owner_last_name = None;
            let (levels, dataset) = selection(&input["structure"])?;
            let invites = match input.get("invites") {
                Some(v) => body(v.clone())?,
                None => vec![],
            };
            let draft = Draft {
                calendar: body(q.clone())?,
                request,
                levels,
                invites,
            };
            (
                Command {
                    registration,
                    draft: Some(draft),
                },
                Some(dataset),
                input["structure"].get("datasetSnapshot").is_some(),
            )
        }
        _ => return Err(Error::Missing),
    };
    command.normalize()?;
    let raw = serde_json::to_vec(&(&command, &dataset)).map_err(|_| Error::Storage)?;
    let digest = digest(&SHA256, &raw)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(Submission {
        command,
        digest,
        snapshot: if snapshot { dataset } else { None },
    })
}

pub fn administration(
    repo: &impl Admissions,
    req: platform::PlatformRequest,
    now: Instant,
) -> Result<Value> {
    let payload = req.body;
    let p = &req.principal;
    match req.path.as_str() {
        "internal-admission" => {
            let command: Command = body(payload["command"].clone())?;
            let caller = Applicant {
                principal: p,
                email: body(payload["email"].clone())?,
                selected: body(payload["selected"].clone())?,
                digest: body(payload["digest"].clone())?,
            };
            let application = Application {
                id: command.registration.id,
                owner_staff_id: command.registration.owner_staff_id,
                creation_invitation_id: command.registration.creation_invitation_id,
                has_draft: command.draft.is_some(),
            };
            let plan = admit(repo, caller, &application, now)?;
            let policy = capabilities(repo, &plan.school)?;
            render((plan, policy))
        }
        "internal-publish-school" => {
            let (plan, created): (Admission, Created) = body(payload)?;
            if plan.subject != p.subject {
                return Err(Error::Forbidden);
            }
            let school = &created.school;
            let publication = Publication {
                id: school.id.clone(),
                owner_subject_id: school.owner_subject_id.clone(),
                name: school.name.clone(),
                short_name: school.short_name.clone(),
                country: school.country.clone(),
                city: school.city.clone(),
                created_at: school.created_at,
                completed: created.result.is_some(),
            };
            publish(repo, &plan, &publication, &integration::Issuer(Value::Null))?;
            match created.result {
                Some(v) => render(v),
                None => render(created.school),
            }
        }
        "internal-release-school" => {
            let plan: Admission = body(payload)?;
            if plan.subject != p.subject {
                return Err(Error::Forbidden);
            }
            repo.release_creation(&plan)?;
            Ok(Value::Null)
        }
        "internal-wizard-completed" => {
            repo.project_completed(&body(payload)?, &p.subject)?;
            Ok(Value::Null)
        }
        _ => Err(Error::Missing),
    }
}

pub fn setup(
    repo: &impl Setup,
    req: SchoolRequest,
    secret: Option<&str>,
    email: bool,
    clock: fn() -> Instant,
) -> Result<Value> {
    let (plan, submission): (Admission, Submission) = body(req.body)?;
    if plan.school != req.school || plan.digest != submission.digest {
        return Err(Error::Forbidden);
    }
    let dataset = match submission.snapshot {
        Some(ds) => ds,
        None => body(published()?["dataset"].take())?,
    };
    let roles = roles()?;
    let security = crate::invitation::Security(secret);
    let issuer = edaya_school::services::onboarding::link::Issuer {
        vault: &security,
        policy: req.policy.as_deref(),
        methods: edaya_school::domain::communications::DeliveryMethods {
            email,
            ..Default::default()
        },
        now: clock(),
    };
    let context = service::SetupContext {
        principal: &req.principal,
        plan: &plan,
        issuer,
        roles: &roles,
        dataset: &dataset,
        clock,
    };
    render(service::execute(repo, context, submission.command)?)
}

pub(crate) fn selected(
    repo: &impl Setup,
    session: &edaya_school::services::Session,
    issuer: &edaya_school::services::onboarding::link::Issuer<'_>,
    path: &str,
    input: Value,
) -> Result<Value> {
    let actor = &session.actor;
    match path {
        "/core/onboarding/complete-wizard" => {
            if !input.is_object()
                || input
                    .get("maxReachedStep")
                    .is_some_and(|v| !matches!(v.as_u64(), Some(1..=4)))
            {
                return Err(Error::Invalid("Invalid wizard step"));
            }
            render(service::complete(repo, actor, issuer.now)?)
        }
        "/core/onboarding/invite-staff-members" => {
            let invites = body(input["invites"].clone())?;
            render(service::invite(repo, actor, issuer, &roles()?, invites)?)
        }
        "/core/onboarding/apply-structure-template" => {
            let (levels, dataset) = selection(&input)?;
            render(service::apply_structure(
                repo,
                actor,
                &dataset,
                &levels,
                body(input["academicYearId"].clone())?,
                issuer.now,
            )?)
        }
        _ => Err(Error::Missing),
    }
}
