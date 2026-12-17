use crate::platform::PlatformRequest;
use crate::request::body;
use crate::response::render;
pub use edaya_crypto::invitation::Security;
use edaya_platform::domain::{
    Error, Instant, Result,
    onboarding::invitation::*,
    support::{Filter, Manager},
};
use edaya_platform::{
    ports::Administration,
    services::onboarding::invitation::{self, Invitations},
};
use serde_json::{Value, json};

pub fn dispatch(
    repo: &impl Administration,
    req: PlatformRequest,
    secret: Option<&str>,
    now: Instant,
) -> Result<Value> {
    let vault = Security(secret);
    let (manager, action, input) = match req.path.as_str() {
        "internal-mail-claim" => return render(invitation::claim(repo, &vault, now)?),
        "internal-mail-complete" => {
            invitation::complete(repo, body(req.body)?)?;
            return Ok(Value::Null);
        }
        "internal-ownership" => {
            let (m, a, v): (Manager, String, Value) = body(req.body)?;
            (Some(m), a, v)
        }
        _ => (
            None,
            req.path
                .strip_prefix("/core/platform/creation-invitations/")
                .ok_or(Error::Missing)?
                .to_string(),
            req.body,
        ),
    };
    let transfer = manager.is_some();
    let service = Invitations::open(repo, &req.principal, manager, action != "list", now)?;
    let cmd = match action.as_str() {
        "list" => {
            let q = if transfer {
                if input != json!({}) {
                    return Err(Error::Invalid("Invalid transfer query"));
                }
                Filter {
                    limit: Some(100),
                    ..Default::default()
                }
            } else {
                body(input)?
            };
            return Ok(json!({"items":service.list(q)?}));
        }
        "issue" if !transfer => {
            if input.get("retainOutgoingStaff").is_some() {
                return Err(Error::Invalid("Invalid invitation"));
            }
            Command::Issue(body(input)?)
        }
        "start" if transfer => Command::Issue(body(input)?),
        "act" => Command::Act(body(input)?),
        _ => return Err(Error::Missing),
    };
    render(service.execute(cmd, &vault)?)
}

#[cfg(test)]
mod tests {
    use super::Security;
    use edaya_platform::ports::onboarding::Vault;
    #[test]
    fn token_matches_pinned_invitation_codec_and_is_bound_to_its_record() {
        let v = Security(Some("fixture-key"));
        let envelope = "Nc_2cNQMqEx_REj5_a_HgdXCf3MM2---jXdFC6BJSMry_A";
        assert_eq!(v.open("administration:test", envelope).unwrap(), "signup");
        assert_eq!(
            v.digest(" signup ").unwrap(),
            "l1:cce7fb300abbe9c669abbccf10e5989e0c9b1cfd08033cca779cabe7ca1a39d4"
        );
        assert!(v.open("other", envelope).is_err());
        assert!(Security(None).seal("test").is_err());
        let sealed = v.seal("test").unwrap();
        let token = v.open("test", &sealed.envelope).unwrap();
        assert_eq!(v.digest(&token).unwrap(), sealed.digest);
        assert_eq!(token.len(), 43);
        assert!(!sealed.envelope.contains(&token));
    }
}
