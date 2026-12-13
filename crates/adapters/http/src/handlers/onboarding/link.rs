use crate::request::body;
use crate::response::render;
use crate::{SchoolRequest, SchoolStore};
use edaya_school::domain::{Assurance, Error, Instant, Result, onboarding::link::*};
use edaya_school::services::{
    Session,
    onboarding::link::{self, Issuer},
};
use serde_json::{Value, json};

pub fn command(
    repo: &impl SchoolStore,
    session: &Session,
    path: &str,
    input: Value,
    issuer: &Issuer<'_>,
) -> Result<Value> {
    let actor = &session.actor;
    match path {
        "/core/commands/link-actor-subject" => {
            render(link::link_subject(repo, actor, body(input)?)?)
        }
        "/core/commands/send-account-invitation" => {
            Ok(json!({"invitation":issuer.issue(repo,actor,body(input)?)?}))
        }
        "/core/commands/resend-account-invitation" => {
            Ok(json!({"invitation":issuer.resend(repo,actor,body(input)?)?}))
        }
        "/core/commands/revoke-account-invitation" => {
            render(link::revoke(repo, actor, body(input)?)?)
        }
        "/core/queries/get-invitation-phone-options" => {
            link::authorize(actor, "ACCESS_CONTROL_MANAGE")?;
            if !input.is_object()
                || input
                    .get("destination")
                    .is_some_and(|v| v.as_str().is_none_or(|s| s.encode_utf16().count() > 32))
            {
                return Err(Error::Invalid("Invalid destination"));
            }
            let catalog = edaya_school::ports::onboarding::Local::invitation_catalog(repo)?;
            Ok(json!({"email":issuer.methods.email,"methods":issuer.methods.invitations(&catalog)}))
        }
        "/core/queries/get-school-messaging-methods" => {
            link::authorize(actor, "SCHOOL_LIFECYCLE_MANAGE")?;
            if session.assurance == Assurance::Standard {
                return Err(Error::Forbidden);
            }
            if input != json!({}) {
                return Err(Error::Invalid("Invalid messaging query"));
            }
            render(&issuer.methods)
        }
        _ => Err(Error::Missing),
    }
}

pub fn internal(
    repo: &impl SchoolStore,
    req: SchoolRequest,
    secret: Option<&str>,
    now: Instant,
) -> Result<Value> {
    let vault = crate::invitation::Security(secret);
    match req.path.as_str() {
        "internal-profile-review" | "internal-profile-contact" => render(link::review(
            repo,
            &body::<String>(req.body)?,
            req.path == "internal-profile-review",
            now,
        )?),
        "internal-profile-claim" => {
            link::accept(repo, body(req.body)?, now)?;
            Ok(Value::Null)
        }
        "internal-profile-list" => {
            Ok(json!({"invitations":link::list(repo,&body::<Inbox>(req.body)?,now)?}))
        }
        "internal-profile-accept" => render(link::accept_guardian(
            repo,
            &req.principal.subject,
            body(req.body)?,
            now,
        )?),
        "internal-profile-mail" => {
            render(link::claim(repo, &body::<String>(req.body)?, &vault, now)?)
        }
        "internal-profile-complete" => {
            link::complete(repo, body(req.body)?)?;
            Ok(Value::Null)
        }
        _ => Err(Error::Missing),
    }
}
