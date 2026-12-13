use crate::domain::{
    Error, Instant, Result, SchoolId, SubjectId, operators::accounts::Inspect, serialize_instant,
};
use edaya_kernel::contact::Language;
pub use edaya_kernel::onboarding::Sealed;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Purpose {
    CreationInvitation,
    OwnershipTransfer,
}

impl Purpose {
    pub fn kind(self) -> &'static str {
        match self {
            Self::CreationInvitation => "creation-invitation",
            Self::OwnershipTransfer => "ownership-transfer",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Pending,
    Consumed,
    Revoked,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Delivery {
    Pending,
    Sent,
    Failed,
    Uncertain,
    Superseded,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub id: String,
    pub revision: u32,
    pub email: String,
    pub locale: Language,
    pub status: State,
    #[serde(serialize_with = "serialize_instant")]
    pub expires_at: Instant,
    pub created_by: SubjectId,
    pub admitted_subject_id: Option<SubjectId>,
    pub consumed_by: Option<SubjectId>,
    pub school_id: Option<SchoolId>,
    pub delivery: Delivery,
    pub delivery_version: u32,
    pub delivery_failure: Option<String>,
    pub outgoing_owner: Option<SubjectId>,
    pub retain_outgoing_staff: bool,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    pub expired: bool,
    pub onboarding_completed: bool,
}

impl Invitation {
    pub fn revoke(&mut self) {
        self.status = State::Revoked;
        self.delivery = Delivery::Superseded;
        self.revision += 1;
    }

    pub fn refresh(&mut self, now: Instant) {
        self.expired = self.status == State::Pending && self.expires_at <= now;
    }

    pub fn record_delivery(&mut self, result: Delivery) -> Result<()> {
        self.delivery_failure = match result {
            Delivery::Sent => None,
            Delivery::Failed => Some("DELIVERY_REJECTED".into()),
            Delivery::Uncertain => Some("DELIVERY_UNCERTAIN".into()),
            _ => return Err(Error::Invalid("Invalid invitation delivery state")),
        };
        self.delivery = result;
        // The queued send may finish before the issuer can act on the response.
        // Delivery receipts are fenced by delivery_version. Only changes to the
        // invitation itself should invalidate the issuer's edit revision.
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Issue {
    pub request_id: String,
    pub email: String,
    #[serde(default)]
    pub locale: Language,
    #[serde(default)]
    pub retain_outgoing_staff: bool,
}

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Resend,
    Revoke,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    pub request_id: String,
    pub id: String,
    pub revision: u32,
    pub action: Action,
}

#[derive(Serialize)]
pub enum Command {
    Issue(Issue),
    Act(Change),
}

impl Command {
    pub fn validate(&mut self) -> Result<()> {
        match self {
            Self::Issue(q) => {
                let mut data = Inspect {
                    request_id: q.request_id.clone(),
                    email: q.email.trim().into(),
                };
                data.validate()?;
                q.request_id = data.request_id;
                q.email = data.email;
            }
            Self::Act(q) => {
                for key in [&mut q.request_id, &mut q.id] {
                    *key = key.trim().into();
                    if key.is_empty() || key.encode_utf16().count() > 200 {
                        return Err(Error::Invalid("Invalid invitation identifier"));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn identity(&self, kind: Purpose) -> (String, &str) {
        match self {
            Self::Issue(q) => (
                if kind == Purpose::OwnershipTransfer {
                    "school.ownership-transfer.issue"
                } else {
                    "platform.creation-invitation.issue"
                }
                .to_owned(),
                &q.request_id,
            ),
            Self::Act(q) => (
                format!(
                    "administration.{}.{}",
                    kind.kind(),
                    if q.action == Action::Revoke {
                        "revoke"
                    } else {
                        "resend"
                    }
                ),
                &q.request_id,
            ),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub idempotency_key: String,
    pub kind: Purpose,
    pub email: String,
    pub locale: Language,
    pub token: String,
    #[serde(serialize_with = "serialize_instant")]
    pub expires_at: Instant,
}

#[derive(Deserialize, Serialize)]
pub struct Work {
    pub id: String,
    pub version: u32,
    pub message: Message,
}

#[derive(Serialize, Deserialize)]
pub struct Receipt {
    pub id: String,
    pub version: u32,
    pub key: String,
    pub result: Delivery,
}
