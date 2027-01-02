//! Exercise the SQL side of the operator protocol with controlled identity replies.
use edaya_application::{
    access::{self, AccountAdministration, AccountResult},
    invitations::{self, Claim, Ownership},
};
use edaya_foundation::Database;
use edaya_foundation::FixtureSql;
use edaya_platform::{
    domain::{
        onboarding::{
            claims::{Acceptance, Decision, Transfer},
            invitation::{Command, Issue},
        },
        operators::accounts::*,
        support::Manager,
        *,
    },
    ports::onboarding::{Claims, Vault},
    services::{
        Platform,
        onboarding::{
            claims,
            invitation::{self, Invitations},
        },
        operators::privilege_check,
    },
};
use edaya_sqlite::platform::{InitialPlatform, PlatformStore, SCHEMA};
use futures_executor::block_on;
use serde_json::json;
use std::cell::Cell;
fn at() -> Instant {
    "2026-09-12T11:00:00Z".parse().unwrap()
}
fn user(name: &str) -> Principal {
    Principal {
        subject: SubjectId::new(name).unwrap(),
        assurance: Assurance::Verified,
        teacher_scope: None,
    }
}
fn db() -> Database {
    let db = Database::open_in_memory().unwrap();
    db.execute_batch(SCHEMA).unwrap();
    let fixture: InitialPlatform =
        serde_json::from_str(include_str!("../../backend/fixtures/platform.json")).unwrap();
    fixture.initialize(&FixtureSql(&db)).unwrap();
    db
}
type Repo<'a> = PlatformStore<FixtureSql<'a>>;
struct Admin<'a> {
    platform: &'a Platform<'a, Repo<'a>>,
    request: Prepared,
    calls: &'a Cell<usize>,
}
impl AccountAdministration for Admin<'_> {
    type Output = serde_json::Value;
    type Error = Error;
    async fn prepare(&self) -> Result<Prepared> {
        Ok(serde_json::from_value(json!(self.request)).unwrap())
    }
    async fn lookup(&self, email: &str, _: Option<&str>) -> Result<Option<Diagnostics>> {
        self.calls.set(self.calls.get() + 1);
        Ok(Some(Diagnostics {
            subject_id: user("new").subject,
            email: email.to_lowercase(),
            status: "active".into(),
            totp_enabled: true,
            active_sessions: 2,
            identifiers: vec![],
            linked_school_ids: vec![],
        }))
    }
    async fn linked(&self, _: &SubjectId) -> Result<Vec<SchoolId>> {
        access::linked_schools(
            vec![SchoolId::new("eden")?, SchoolId::new("former")?],
            async |id| Ok(id.as_str() == "eden"),
        )
        .await
    }
    async fn create(self, cmd: CreateOperator, a: Option<Diagnostics>) -> Result<Self::Output> {
        Ok(json!(self.platform.finish_operator(cmd, a, at())?))
    }
    async fn finish(self, cmd: Inspect, a: Option<Diagnostics>) -> Result<Self::Output> {
        Ok(json!(self.platform.finish_account(cmd, a, at())?))
    }
    async fn revoke(self, cmd: Revoke, operator: SubjectId) -> Result<Revoked> {
        assert_eq!(operator, user("auditor").subject);
        assert_eq!(cmd.reason, "lost device");
        Ok(Revoked {
            event_id: cmd.request_id,
            audit_projection_pending: true,
        })
    }
}
#[edaya_foundation::scenario]
fn delegated_operator_grants_are_scoped_and_replayed_once() -> Result<()> {
    let db = db();
    let repo = PlatformStore::new(FixtureSql(&db));
    let platform = Platform::open(&repo, &user("admin"))?;
    let calls = Cell::new(0);
    let grant = |right: &str| {
        let request = platform.operator_request(CreateOperator {
            request_id: right.into(),
            email: "new@example.test".into(),
            permissions: vec![right.into()],
        })?;
        match block_on(access::administer(Admin {
            platform: &platform,
            request,
            calls: &calls,
        }))? {
            AccountResult::Saved(v) => Ok(v),
            _ => unreachable!(),
        }
    };
    assert!(matches!(
        grant("PLATFORM_ACCOUNT_READ"),
        Err(Error::Forbidden)
    ));
    assert!(privilege_check(&repo, &user("new").subject)?.is_some());
    let row = grant("PLATFORM_SCHOOL_READ")?;
    assert_eq!(grant("PLATFORM_SCHOOL_READ")?, row);
    assert!(privilege_check(&repo, &user("new").subject)?.is_none());
    assert_eq!(
        platform
            .operators()?
            .iter()
            .filter(|o| o.subject_id == user("new").subject)
            .count(),
        1
    );
    let id = serde_json::from_value(row["id"].clone()).unwrap();
    platform.deactivate(id, "disable".into(), 1, "Leaving the team".into(), at())?;
    assert!(privilege_check(&repo, &user("new").subject)?.is_some());
    assert!(Platform::open(&repo, &user("new")).is_err());
    Ok(())
}
#[edaya_foundation::scenario]
fn account_inspection_revalidates_links_and_replays_the_audited_view() -> Result<()> {
    let db = db();
    let repo = PlatformStore::new(FixtureSql(&db));
    let platform = Platform::open(&repo, &user("auditor"))?;
    let calls = Cell::new(0);
    let run = |request| {
        block_on(access::administer(Admin {
            platform: &platform,
            request,
            calls: &calls,
        }))
    };
    let inspect = |email: &str| {
        platform.inspect_account(Inspect {
            request_id: "inspect".into(),
            email: email.into(),
        })
    };
    let AccountResult::Saved(view) = run(inspect("new@example.test")?)? else {
        panic!()
    };
    assert_eq!(view["linkedSchoolIds"], json!(["eden"]));
    let AccountResult::Completed(prior) = run(inspect("new@example.test")?)? else {
        panic!()
    };
    assert_eq!(json!(prior), view);
    assert_eq!(calls.get(), 1);
    assert!(inspect("other@example.test").is_err());
    let cmd = platform.revoke_account(Revoke {
        request_id: "revoke".into(),
        subject_id: user("new").subject,
        reason: "  lost device ".into(),
    })?;
    let AccountResult::Revoked(receipt) = run(cmd)? else {
        panic!()
    };
    assert!(receipt.audit_projection_pending);
    Ok(())
}

struct TransferHost<'a> {
    repo: &'a Repo<'a>,
    interrupt: Cell<bool>,
}
impl Ownership for TransferHost<'_> {
    type Error = Error;
    async fn apply(&self, _: &Transfer) -> Result<Decision> {
        Ok(Decision::Accepted)
    }
    async fn finalize(&self, p: Transfer, result: Decision) -> Result<Decision> {
        if self.interrupt.replace(false) {
            return Err(Error::Storage);
        }
        claims::finalize(self.repo, &p, result, at())
    }
}
#[edaya_foundation::scenario]
fn ownership_recovery_preserves_the_reserved_recipient_and_blocks_a_competing_claim() -> Result<()>
{
    let db = db();
    let repo = PlatformStore::new(FixtureSql(&db));
    let vault = edaya_crypto::invitation::Security(Some("fixture-secret"));
    let manager = Manager {
        subject: user("owner").subject,
        staff_id: ActorId::new("staff-id")?,
        school_id: SchoolId::new("eden")?,
        configure: true,
    };
    let issue = Invitations::open(&repo, &user("owner"), Some(manager), true, at())?.execute(
        Command::Issue(Issue {
            email: "next@example.test".into(),
            request_id: "handover".into(),
            locale: Default::default(),
            retain_outgoing_staff: true,
        }),
        &vault,
    )?;
    let mail = invitation::claim(&repo, &vault, at())?.unwrap();
    let digest = vault.digest(&mail.message.token)?;
    assert!(claims::review(&repo, "missing", true, at())?.is_none());
    assert!(claims::review(&repo, &digest, true, issue.expires_at)?.is_none());
    let review = claims::review(&repo, &digest, true, at())?.unwrap();
    assert_eq!(review.kind, "school-ownership");
    let request = |name: &str| {
        Claim::Accept(Acceptance {
            id: issue.id.clone(),
            request_id: format!("accept-{name}"),
            subject_id: user(name).subject,
            version: review.version,
        })
    };
    let host = TransferHost {
        repo: &repo,
        interrupt: Cell::new(true),
    };
    let run = |claim: Claim| {
        block_on(invitations::ownership(&host, async || {
            claim.begin(&repo, at())
        }))
    };
    assert!(matches!(
        run(request("owner")),
        Err(Error::Conflict("INVITATION_UNAVAILABLE", _))
    ));
    assert_eq!(run(request("next")), Err(Error::Storage));
    assert!(matches!(
        run(request("other")),
        Err(Error::Conflict("INVITATION_UNAVAILABLE", _))
    ));
    let reserved = repo.outstanding(None)?.unwrap();
    assert_eq!(reserved.command.subject_id, user("next").subject);
    // A stale completion cannot displace the actual winner or clear its reservation.
    let mut stale = reserved.clone();
    stale.command.subject_id = user("other").subject;
    assert!(matches!(
        block_on(invitations::transfer(&host, stale)),
        Err(Error::Conflict("INVITATION_UNAVAILABLE", _))
    ));
    assert!(repo.outstanding(None)?.as_ref() == Some(&reserved));
    run(Claim::Resume)?;
    run(request("next"))?;
    assert!(repo.outstanding(None)?.is_none());
    assert!(repo.accepted(&reserved.command)?);
    assert!(claims::finalize(&repo, &reserved, Decision::Accepted, at())? == Decision::Accepted);
    Ok(())
}
#[edaya_foundation::scenario]
fn routing_ignores_suspended_schools_and_rechecks_live_membership() -> Result<()> {
    let db = db();
    let repo = PlatformStore::new(FixtureSql(&db));
    let active = SchoolId::new("eden")?;
    let paused = SchoolId::new("paused")?;
    assert_eq!(
        invitations::locate_active(&repo, || Ok(vec![paused.clone(), active.clone()]))?,
        std::slice::from_ref(&active)
    );
    assert!(invitations::profile_target(&repo, || Ok(Some((paused, "pending".into())))).is_err());
    assert_eq!(
        invitations::profile_target(&repo, || Ok(Some((active.clone(), "current".into()))))?
            .unwrap()
            .0,
        active
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn invitation_routing_reloads_settings_and_keeps_missing_tenants_active() -> Result<()> {
    use edaya_platform::services::capabilities;

    let db = db();
    let repo = PlatformStore::new(FixtureSql(&db));
    let missing = SchoolId::new("missing")?;
    let locate = || invitations::locate_active(&repo, || Ok(vec![missing.clone()]));
    let before = capabilities(&repo, &missing)?;
    assert!(before.active && before.automatic_invitations);
    assert_eq!(before.revision, 0);
    assert_eq!(locate()?, std::slice::from_ref(&missing));

    edaya_foundation::atomic(&db, |tx| {
        let store = PlatformStore::new(FixtureSql(tx));
        let admin = Platform::open(&store, &user("admin"))?;
        let mut current = admin.settings()?;
        current.settings.automatic_invitations_default = false;
        admin.change(
            Change::Settings(SettingsCommand {
                request_id: "manual-invitations".into(),
                revision: current.revision,
                settings: current.settings,
                reason: "Disable automatic invitations".into(),
            }),
            at(),
        )
    })?;
    let after = capabilities(&repo, &missing)?;
    assert_eq!(after.system_revision, before.system_revision + 1);
    assert!(after.active && !after.automatic_invitations);
    assert_eq!(locate()?, std::slice::from_ref(&missing));

    // Activity comes from the tenant, so an unavailable settings row makes
    // a stale settings snapshot observable through the filter itself.
    db.execute_batch("DELETE FROM system_settings").unwrap();
    assert!(matches!(
        locate(),
        Err(Error::Conflict("ADMIN_SETTINGS_UNAVAILABLE", _))
    ));
    assert!(invitations::locate_active(&repo, || Ok(vec![]))?.is_empty());
    Ok(())
}

#[edaya_foundation::scenario]
fn invitation_routing_propagates_unreadable_tenants_instead_of_returning_partial_results()
-> Result<()> {
    let db = db();
    let repo = PlatformStore::new(FixtureSql(&db));
    db.execute_batch("UPDATE tenants SET doc=json_remove(doc,'$.name') WHERE id='other'")
        .unwrap();
    assert_eq!(
        invitations::locate_active(&repo, || Ok(vec![
            SchoolId::new("eden")?,
            SchoolId::new("other")?
        ])),
        Err(Error::Storage)
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn only_the_revoking_operator_can_project_the_audit_event_and_retries_are_idempotent() -> Result<()>
{
    use edaya_platform::services::projections::revocation;
    let db = db();
    let repo = PlatformStore::new(FixtureSql(&db));
    let event = Event {
        id: "revoke-sessions".into(),
        actor_id: user("auditor").subject,
        resource_id: user("new").subject,
        reason: "lost device".into(),
        created_at: at(),
    };
    let recorded = || {
        db.query_row("SELECT count(*) FROM platform_audit WHERE id='revoke-sessions' AND actor='auditor' AND resource_id='new'",[],|r|r.get::<_,u32>(0)).unwrap()
    };
    assert_eq!(
        revocation(&repo, &event.resource_id, &event),
        Err(Error::Forbidden)
    );
    assert_eq!(recorded(), 0);
    for _ in 0..2 {
        revocation(&repo, &event.actor_id, &event)?;
    }
    assert_eq!(recorded(), 1);
    Ok(())
}

#[edaya_foundation::scenario]
fn a_teacher_code_limits_discovery_and_may_not_select_another_school() -> Result<()> {
    use edaya_school::domain::{Identity, Kind};
    struct Directory;
    impl access::Directory for Directory {
        type Error = Error;
        async fn candidates(&self, _: &Principal) -> Result<Vec<SchoolId>> {
            Ok(vec![SchoolId::new("former")?, SchoolId::new("eden")?])
        }
        async fn live_profiles(
            &self,
            _: &Principal,
            schools: Vec<SchoolId>,
        ) -> Result<Vec<Identity>> {
            assert_eq!(schools, [SchoolId::new("eden")?]);
            Ok(vec![Identity {
                kind: Kind::Teacher,
                actor_id: ActorId::new("teacher-id")?,
                school_id: schools[0].clone(),
                school_name: "Eden".into(),
                school_short_name: "ED".into(),
            }])
        }
    }
    let mut p = user("t-account");
    p.teacher_scope =
        Some(serde_json::from_value(json!({"schoolId":"eden","teacherId":"teacher-id"})).unwrap());
    assert_eq!(access::unrestricted(&p), Err(Error::Forbidden));
    assert_eq!(access::select_school(&p, None)?.as_str(), "eden");
    assert_eq!(
        access::select_school(&p, Some(SchoolId::new("former")?)),
        Err(Error::Forbidden)
    );
    assert_eq!(block_on(access::discover(&Directory, &p))?.len(), 1);
    assert!(
        block_on(access::implicit(&p, false, true, true, async || panic!(
            "scoped login must not discover other roles"
        )))?
        .is_none()
    );
    Ok(())
}

#[edaya_foundation::scenario]
fn only_onboarding_can_infer_the_single_staff_role_of_a_multi_role_account() -> Result<()> {
    use edaya_school::domain::{Identity, Kind};
    let owner = user("owner");
    let profiles = async || {
        Ok(vec![Kind::Guardian, Kind::Staff]
            .into_iter()
            .map(|kind| Identity {
                kind,
                actor_id: ActorId::new(if kind == Kind::Staff {
                    "staff-id"
                } else {
                    "guardian-id"
                })
                .unwrap(),
                school_id: SchoolId::new("eden").unwrap(),
                school_name: "Eden".into(),
                school_short_name: "ED".into(),
            })
            .collect())
    };
    assert!(matches!(
        block_on(access::implicit(&owner, false, true, false, profiles)),
        Err(Error::Forbidden)
    ));
    let implicit = block_on(access::implicit(&owner, false, false, true, profiles))?.unwrap();
    assert_eq!(implicit.actor_id.as_str(), "staff-id");
    assert!(
        block_on(access::implicit(&owner, true, true, true, async || panic!(
            "explicit role wins"
        )))?
        .is_none()
    );
    Ok(())
}

use edaya_application::delivery::{self, DeliveryQuota, InvitationProvider};
use edaya_school::domain::notifications::dispatch::Acknowledgment;
use serde_json::Value;
struct Transport<'a> {
    db: &'a Database,
    key: String,
    attempts: Cell<usize>,
    confirmed_throttle: bool,
}
impl DeliveryQuota for Transport<'_> {
    async fn reserve(&self, method: &str, attempt: Option<&str>) -> bool {
        assert_eq!(method, "email");
        assert_eq!(attempt, None);
        true
    }
}
impl InvitationProvider for Transport<'_> {
    async fn delay(&self, seconds: u64) {
        assert_eq!(seconds, 5)
    }
    async fn send(&self, message: &Value) -> std::result::Result<(), Acknowledgment> {
        assert!(self.db.is_autocommit());
        assert_eq!(message["idempotencyKey"], self.key);
        assert_eq!(message["email"], "head@example.test");
        self.attempts.set(self.attempts.get() + 1);
        match (self.confirmed_throttle, self.attempts.get()) {
            (true, 1) => Err(Acknowledgment::Retry),
            (true, 2) => Ok(()),
            (false, 1) => Err(Acknowledgment::Uncertain),
            _ => panic!("unexpected duplicate invitation"),
        }
    }
}
// Claim, external attempt, and receipt must be three independent steps.
// Run the production sender within each target, including its retry policy.
#[edaya_foundation::scenario]
fn administration_mail_reuses_the_claim_key_and_never_retries_unknown_delivery() -> Result<()> {
    for (confirmed_throttle, expected, attempts) in [(false, "uncertain", 1), (true, "sent", 2)] {
        let db = db();
        let vault = edaya_crypto::invitation::Security(Some("fixture-secret"));
        let auditor = user("auditor");
        let issued = edaya_foundation::atomic(&db, |tx| {
            let store = PlatformStore::new(FixtureSql(tx));
            Invitations::open(&store, &auditor, None, true, at())?.execute(
                Command::Issue(Issue {
                    email: "head@example.test".into(),
                    request_id: "offer".into(),
                    locale: Default::default(),
                    retain_outgoing_staff: false,
                }),
                &vault,
            )
        })?;
        let claim = || {
            edaya_foundation::atomic(&db, |tx| {
                invitation::claim(&PlatformStore::new(FixtureSql(tx)), &vault, at())
            })
        };
        let work = claim()?.expect("claimed mail");
        assert_eq!(work.id, issued.id);
        let provider = Transport {
            db: &db,
            key: work.message.idempotency_key.clone(),
            attempts: Cell::new(0),
            confirmed_throttle,
        };
        let label = block_on(delivery::send_administration(
            &provider,
            work,
            async |receipt| {
                assert_eq!(receipt.key, provider.key);
                assert_eq!(receipt.id, issued.id);
                edaya_foundation::atomic(&db, |tx| {
                    invitation::complete(&PlatformStore::new(FixtureSql(tx)), receipt)
                })
                .unwrap();
                Ok::<_, serde_json::Error>(())
            },
        ))
        .unwrap();
        assert_eq!(label, expected);
        assert_eq!(provider.attempts.get(), attempts);
        assert!(claim()?.is_none());
        let store = PlatformStore::new(FixtureSql(&db));
        let saved = Invitations::open(&store, &auditor, None, false, at())?
            .list(serde_json::from_value(json!({})).unwrap())?;
        assert_eq!(json!(saved[0].delivery), expected);
        edaya_foundation::observe(json!([label, provider.attempts.get(), saved[0].delivery]));
    }
    Ok(())
}
