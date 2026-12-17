//! Direct driving adapter. The package cannot import the HTTP adapter or Worker.
use edaya_application::onboarding::{self, ProvisionFailure, SchoolProvisioning, Submission};
use edaya_foundation::Database;
use edaya_foundation::{FixtureSql, transaction};
use edaya_platform::{
    domain::{
        Effective,
        integrations::{Access, Key},
        onboarding::{
            Admission,
            claims::Acceptance,
            invitation::{Command as Invitation, Issue},
        },
    },
    ports::Credentials,
    services::onboarding::{Applicant, claims, invitation::Invitations},
};
use edaya_school::{
    domain::{
        onboarding::{Created, Draft},
        *,
    },
    services::onboarding::{SetupContext, link::Issuer},
};
use edaya_sqlite::{Store, platform::PlatformStore};
use serde_json::{Value, json};

pub(crate) fn clock() -> Instant {
    "2026-10-31T08:30:00.000Z".parse().unwrap()
}
pub(crate) fn db(schema: &str) -> Database {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    db.execute_batch(schema).unwrap();
    db
}
pub(crate) fn user(name: &str) -> Principal {
    Principal {
        subject: SubjectId::new(name).unwrap(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    }
}
struct CredentialsFixture;
impl Credentials for CredentialsFixture {
    fn issue(&self) -> Result<Key> {
        Ok(Key {
            plaintext: "fixture".into(),
            prefix: "fixture".into(),
            digest: "fixture".into(),
        })
    }
    fn access(&self, _: &str) -> Result<Option<Access>> {
        Ok(None)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Stop {
    None,
    Rejected,
    LostReply,
    Ready,
    Publish,
}
pub(crate) struct Host {
    invitation: String,
    pub(crate) school: Database,
    pub(crate) platform: Database,
    pub(crate) stop: Stop,
    pub(crate) strong: bool,
}
impl Host {
    pub(crate) fn new() -> Result<Self> {
        let platform = db(edaya_sqlite::platform::SCHEMA);
        let fixtures: edaya_sqlite::platform::InitialPlatform =
            serde_json::from_str(include_str!("../../../backend/fixtures/platform.json")).unwrap();
        fixtures.initialize(&FixtureSql(&platform))?;
        let repo = PlatformStore::new(FixtureSql(&platform));
        let vault = edaya_crypto::invitation::Security(Some("test"));
        let admin = Invitations::open(&repo, &user("auditor"), None, true, clock())?;
        let issue = admin.execute(
            Invitation::Issue(Issue {
                email: "creator@example.test".into(),
                request_id: "issue".into(),
                locale: Default::default(),
                retain_outgoing_staff: false,
            }),
            &vault,
        )?;
        claims::accept(
            &repo,
            Acceptance {
                id: issue.id.clone(),
                request_id: "accept".into(),
                subject_id: user("creator").subject,
                version: 1,
            },
            clock(),
        )?;
        Ok(Self {
            invitation: issue.id,
            school: db(edaya_sqlite::SCHEMA),
            platform,
            stop: Stop::None,
            strong: false,
        })
    }

    pub(crate) fn submission(&self, fixture: &Value) -> Result<Submission> {
        let mut registration = fixture["school"].clone();
        registration["id"] = fixture["schoolId"].clone();
        registration["creationInvitationId"] = json!(self.invitation);
        let registration = serde_json::from_value(registration).unwrap();
        let draft = Draft {
            request: fixture["requestId"].as_str().unwrap().into(),
            invites: serde_json::from_value(fixture["invites"].clone()).unwrap(),
            calendar: serde_json::from_value(fixture["school"].clone()).unwrap(),
            levels: serde_json::from_value(fixture["structure"].clone()).unwrap(),
        };
        onboarding::catalog::Provision {
            school: serde_json::from_value(fixture["schoolId"].clone()).unwrap(),
            registration,
            invitation: Some(self.invitation.clone()),
            owner_identifier: None,
            draft,
            snapshot: None,
            reference: None,
        }
        .submission()
    }
}
impl SchoolProvisioning for Host {
    type Published = Created;
    fn require_strong(&self) -> bool {
        self.strong
    }
    type Failure = Error;
    async fn primary_email(&mut self, _: &Principal) -> Result<Option<String>> {
        Ok(Some("creator@example.test".into()))
    }
    async fn reserve(
        &mut self,
        p: &Principal,
        email: Option<String>,
        selected: Option<&str>,
        input: &Submission,
    ) -> Result<(Admission, Box<Effective>)> {
        let caller = Applicant {
            principal: p,
            email,
            selected: selected.map(SchoolId::new).transpose()?,
            digest: input.digest.clone(),
        };
        transaction(&mut self.platform, |tx| {
            onboarding::reserve(&PlatformStore::new(tx), caller, &input.command, clock())
                .map(|(a, s)| (a, Box::new(s)))
        })
    }
    async fn provision(
        &mut self,
        p: &Principal,
        plan: &Admission,
        policy: Box<Effective>,
        input: Submission,
    ) -> std::result::Result<Created, ProvisionFailure<Error>> {
        if self.stop == Stop::Rejected {
            return Err(ProvisionFailure::Rejected(Error::Forbidden));
        }
        let value = transaction(&mut self.school, |tx| {
            let repo = Store::for_setup(tx, &plan.school)?;
            let roles = onboarding::catalog::roles()?;
            let dataset = match input.snapshot {
                Some(ds) => ds,
                None => serde_json::from_value(onboarding::catalog::dataset(None)?).unwrap(),
            };
            let context = SetupContext {
                principal: p,
                plan,
                issuer: Issuer {
                    vault: &edaya_crypto::invitation::Security(Some("test")),
                    policy: Some(&policy),
                    methods: Default::default(),
                    now: clock(),
                },
                roles: &roles,
                dataset: &dataset,
                clock,
            };
            onboarding::provision(&repo, &plan.school, context, &input.digest, input.command)
        })
        .map_err(ProvisionFailure::Unknown)?;
        if self.stop == Stop::LostReply {
            return Err(ProvisionFailure::Unknown(Error::Storage));
        }
        Ok(value)
    }
    async fn ensure_ready(&mut self, id: &SchoolId) -> Result<()> {
        Store::open(FixtureSql(&self.school), id)?;
        if self.stop == Stop::Ready {
            return Err(Error::Storage);
        }
        Ok(())
    }
    async fn release(&mut self, p: &Principal, a: &Admission) -> Result<()> {
        transaction(&mut self.platform, |tx| {
            onboarding::release(&PlatformStore::new(tx), p, a)
        })
    }
    async fn publish(&mut self, p: &Principal, a: Admission, c: Created) -> Result<Created> {
        if self.stop == Stop::Publish {
            return Err(Error::Storage);
        }
        transaction(&mut self.platform, |tx| {
            onboarding::publish_created(&PlatformStore::new(tx), p, &a, &c, &CredentialsFixture)
        })?;
        Ok(c)
    }
}
