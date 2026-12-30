use edaya_school::domain::{ActorId, Error, Kind, Principal, Result, SchoolId, YearId};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Clone, Serialize, Deserialize)]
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
        if let Some(route) = crate::handlers::finance::billing::route(&self.method, path) {
            return route.operation();
        }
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
            query: self.method == "GET"
                || path.starts_with("/core/queries/")
                || (self.method == "POST"
                    && path.starts_with("/core/entities/")
                    && matches!(path.rsplit('/').next(), Some("list" | "one" | "count"))),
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

/// Untrusted metadata used only to report a replacement build.
pub struct MobileBuild {
    pub app: String,
    pub platform: String,
    pub build: i32,
}

pub fn mobile_build(header: impl Fn(&str) -> Option<String>) -> Option<MobileBuild> {
    let app = header("X-Edaya-App")?;
    let platform = header("X-Edaya-Platform")?;
    let build = header("X-Edaya-Build")?;
    if !matches!(app.as_str(), "guardian" | "teacher")
        || !matches!(platform.as_str(), "ios" | "android")
        || build.starts_with('0')
        || !build.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let build = build.parse::<i32>().ok()?;
    Some(MobileBuild {
        app,
        platform,
        build,
    })
}

#[cfg(test)]
mod mobile_tests {
    use super::*;

    #[test]
    fn mobile_discovery_requires_a_complete_native_build_report() {
        let report = |app: &str, platform: &str, build: &str| {
            mobile_build(|key| match key {
                "X-Edaya-App" => Some(app.to_owned()),
                "X-Edaya-Platform" => Some(platform.to_owned()),
                "X-Edaya-Build" if !build.is_empty() => Some(build.to_owned()),
                _ => None,
            })
        };
        for app in ["guardian", "teacher"] {
            for platform in ["android", "ios"] {
                let parsed = report(app, platform, "2147483647").unwrap();
                assert_eq!(parsed.app, app);
                assert_eq!(parsed.platform, platform);
                assert_eq!(parsed.build, i32::MAX);
            }
        }
        for bad in ["", "0", "01", "+1", "-1", "1.0", "1,2", "2147483648"] {
            assert!(report("guardian", "ios", bad).is_none());
        }
        assert!(report("admin", "ios", "1").is_none());
        assert!(report("teacher", "web", "1").is_none());
    }
}
