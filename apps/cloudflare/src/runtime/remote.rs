//! Preserve private handler responses without exposing transport to shared workflows.
use super::*;
pub(super) enum Failure {
    Domain(Error),
    Reply(Response),
    Transport(worker::Error),
}
pub(super) type Remote<T> = std::result::Result<T, Failure>;
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Self::Domain(e)
    }
}
impl From<worker::Error> for Failure {
    fn from(e: worker::Error) -> Self {
        Self::Transport(e)
    }
}
impl From<serde_json::Error> for Failure {
    fn from(e: serde_json::Error) -> Self {
        Self::Transport(e.into())
    }
}
impl Failure {
    pub(super) fn provision(self) -> edaya_application::onboarding::ProvisionFailure<Self> {
        use edaya_application::onboarding::ProvisionFailure::*;
        match &self {
            Self::Reply(response) if response.status_code() < 500 => Rejected(self),
            _ => Unknown(self),
        }
    }
}
pub(super) fn checked(res: Response) -> Remote<Response> {
    if res.status_code() == 200 {
        Ok(res)
    } else {
        Err(Failure::Reply(res))
    }
}
pub(super) fn respond(res: Remote<Response>) -> Result<Response> {
    match res {
        Err(Failure::Domain(e)) => reply(Err(e)),
        Ok(r) | Err(Failure::Reply(r)) => Ok(r),
        Err(Failure::Transport(e)) => Err(e),
    }
}
