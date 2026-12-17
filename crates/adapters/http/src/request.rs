use edaya_school::domain::{ActorId, Error, Kind, Principal, Result, SchoolId, YearId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Serialize, Deserialize)]
pub struct SchoolRequest {
    pub policy: Option<Box<edaya_platform::domain::Effective>>,
    pub method: String,
    pub path: String,
    pub principal: Principal,
    pub school: SchoolId,
    pub year: Option<YearId>,
    pub kind: Option<Kind>,
    pub actor: Option<ActorId>,
    pub body: Value,
}

impl SchoolRequest {
    pub fn operation(&self) -> edaya_application::school::Operation {
        use edaya_application::school::{Action::*, Operation};
        let path = self.path.as_str();
        let action = match path {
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
            | "internal-profile-complete" => Invitation,
            "/core/commands/link-actor-subject" => Link,
            "/core/commands/configure-grading" | "/core/commands/retry-grading" => Grade,
            "internal-operation-retry"
            | "/core/commands/request-document-issuance"
            | "/core/commands/publish-report-comment-correction"
            | "/core/commands/publish-report-card-result"
            | "/core/commands/request-document-issuance-batch"
            | "/core/commands/retry-document-issuance"
            | "/core/commands/correct-document-issuance" => Issue,
            "/core/commands/enroll-student"
            | "/core/commands/close-enrollment"
            | "/core/commands/promote-student"
            | "/core/commands/transfer-student"
            | "/core/commands/graduate-student" => Placement,
            "/core/commands/retry-auto-billing" => ChangeBilling,
            "/core/imports/confirm" | "internal-import-authorization" => Import,
            "/core/commands/update-teacher-self-profile"
            | "/core/commands/update-teacher-profile" => EditTeacher,
            p if p.starts_with("/core/commands/") && p.ends_with("-family-feedback-campaign") => {
                Feedback
            }
            p if p.ends_with("-catalog-service") || p.ends_with("-academic-year-profile") => {
                ChangeBilling
            }
            p if p.ends_with("-upload")
                || p.starts_with("internal-file-")
                || p.contains("student-photo")
                || p.contains("issuance-asset")
                || p.ends_with("teacher-signature") =>
            {
                Attachment
            }
            _ => Other,
        };
        Operation {
            action,
            public: path.starts_with("/core/") && path != "/core/authorization/profiles",
            query: self.method == "GET" || path.starts_with("/core/queries/"),
        }
    }
    pub(crate) fn scope(
        &self,
        now: edaya_school::domain::Instant,
    ) -> Result<edaya_school::services::Scope<'_>> {
        Ok(edaya_school::services::Scope {
            school: &self.school,
            principal: &self.principal,
            selection: edaya_school::services::Selection {
                kind: self.kind,
                actor_id: self.actor.clone(),
                year: self.year.clone(),
            },
            policy: self.policy.as_deref().ok_or(Error::Forbidden)?,
            now,
        })
    }
}

pub(crate) fn body<T: DeserializeOwned>(input: Value) -> Result<T> {
    serde_json::from_value(input).map_err(|_| Error::Invalid("Invalid request body"))
}

pub(crate) fn uuid_format(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
