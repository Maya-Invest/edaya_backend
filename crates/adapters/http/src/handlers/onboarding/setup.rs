use crate::SchoolRequest;
use crate::handlers::platform::{self, integration};
use crate::request::body;
use crate::response::render;
use edaya_application::onboarding as flow;
use edaya_platform::{ports::onboarding::Admissions, services::onboarding::Applicant};
use edaya_school::domain::onboarding::{curriculum::Dataset, *};
use edaya_school::domain::{Error, Instant, Result, SchoolId};
use edaya_school::{ports::onboarding::Setup, services::onboarding as service};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};

use flow::catalog::{self as curriculum, Provision, roles};

pub fn catalog(path: &str, input: Value) -> Result<Value> {
    let country = input.get("country").and_then(Value::as_str);
    match path {
        "/core/onboarding/datasets" => Ok(json!({"datasets":curriculum::choices(country)?})),
        "/core/onboarding/structure-templates" => {
            let (code, templates) = curriculum::templates(country)?;
            Ok(json!({"countryCode":code,"templates":templates}))
        }
        _ => {
            let (id, version) = path
                .strip_prefix("/core/onboarding/datasets/")
                .and_then(|v| v.split_once('/'))
                .filter(|(i, v)| !i.is_empty() && !v.is_empty() && !v.contains('/'))
                .ok_or(Error::Missing)?;
            curriculum::dataset(Some((
                &percent_decode_str(id).decode_utf8_lossy(),
                &percent_decode_str(version).decode_utf8_lossy(),
            )))
        }
    }
}
struct Structure {
    snapshot: Option<Dataset>,
    reference: Option<(String, String)>,
    levels: edaya_school::domain::onboarding::curriculum::Selection,
}
fn structure(input: &Value) -> Result<Structure> {
    if input.get("templateSnapshots").is_some() {
        return Err(Error::Invalid("Supply one canonical dataset"));
    }
    let reference = input
        .get("dataset")
        .map(|v| {
            Ok((
                v["id"]
                    .as_str()
                    .ok_or(Error::Invalid("Missing dataset id"))?
                    .to_owned(),
                v["version"]
                    .as_str()
                    .ok_or(Error::Invalid("Missing dataset version"))?
                    .to_owned(),
            ))
        })
        .transpose()?;
    Ok(Structure {
        reference,
        snapshot: input
            .get("datasetSnapshot")
            .cloned()
            .map(body)
            .transpose()?,
        levels: body(json!({"templates":input["templates"],"levels":input["levels"]}))?,
    })
}

pub use edaya_application::onboarding::Submission;

pub fn submission(path: &str, input: Value) -> Result<Submission> {
    match path {
        "/core/onboarding/register-school" => Submission::normalized(
            Command {
                registration: body(input)?,
                draft: None,
            },
            None,
            false,
        ),
        "/core/onboarding/provision" => {
            let q = &input["school"];
            let registration: Registration = body(q.clone())?;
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
            let structure = structure(&input["structure"])?;
            Provision {
                school: id,
                registration,
                invitation: body(input["creationInvitationId"].clone())?,
                owner_identifier: body(input["ownerIdentifier"].clone())?,
                draft: Draft {
                    request,
                    calendar: body(q.clone())?,
                    levels: structure.levels,
                    invites: input
                        .get("invites")
                        .cloned()
                        .map(body)
                        .transpose()?
                        .unwrap_or_default(),
                },
                snapshot: structure.snapshot,
                reference: structure.reference,
            }
            .submission()
        }
        _ => Err(Error::Missing),
    }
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
            render(flow::reserve(repo, caller, &command, now)?)
        }
        "internal-publish-school" => {
            let (plan, created): (Admission, Created) = body(payload)?;
            flow::publish_created(repo, p, &plan, &created, &integration::Issuer(Value::Null))?;
            match created.result {
                Some(v) => render(v),
                None => render(created.school),
            }
        }
        "internal-release-school" => {
            let plan: Admission = body(payload)?;
            flow::release(repo, p, &plan)?;
            Ok(Value::Null)
        }
        "internal-wizard-completed" => {
            flow::project_completion(repo, p, &body(payload)?)?;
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
    let dataset = match submission.snapshot {
        Some(ds) => ds,
        None => body(curriculum::dataset(None)?)?,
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
    render(flow::provision(
        repo,
        &req.school,
        context,
        &submission.digest,
        submission.command,
    )?)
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
            let fields = input
                .as_object()
                .ok_or(Error::Invalid("Invalid wizard step"))?;
            curriculum::wizard_step(
                fields
                    .get("maxReachedStep")
                    .map(|n| n.as_u64().ok_or(Error::Invalid("Invalid wizard step")))
                    .transpose()?,
            )?;
            render(service::complete(repo, actor, issuer.now)?)
        }
        "/core/onboarding/invite-staff-members" => {
            let invites = body(input["invites"].clone())?;
            render(service::invite(repo, actor, issuer, &roles()?, invites)?)
        }
        "/core/onboarding/apply-structure-template" => {
            let Structure {
                levels,
                snapshot,
                reference,
            } = structure(&input)?;
            let dataset = curriculum::resolve(
                snapshot,
                reference.as_ref().map(|(id, v)| (id.as_str(), v.as_str())),
                &levels,
            )?;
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
