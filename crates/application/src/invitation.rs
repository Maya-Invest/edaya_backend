use super::platform::{Administration, Platform};
use chrono::Days;
use edaya_domain::{
    ActorId, Error, Instant, Principal, Result, SchoolId, SubjectId,
    invitation::*,
    support::{Filter, Manager},
};
pub trait Vault {
    fn seal(&self, id: &str) -> Result<Sealed>;
    fn open(&self, id: &str, envelope: &str) -> Result<String>;
    fn digest(&self, token: &str) -> Result<String>;
}
pub struct Caller {
    pub actor: ActorId,
    pub subject: SubjectId,
    pub school: Option<SchoolId>,
    pub kind: Purpose,
}
pub struct Queued {
    pub key: String,
    pub row: Invitation,
    pub envelope: String,
    pub kind: Purpose,
}
pub trait InvitationStore {
    fn invitation_id(&self) -> String;
    fn invitations(&self, caller: &Caller, q: &Filter) -> Result<Vec<Invitation>>;
    fn invitation(&self, id: &str, kind: Purpose) -> Result<Option<Invitation>>;
    fn replay_invitation(&self, caller: &Caller, input: &Command) -> Result<Option<Invitation>>;
    fn write_invitation(
        &self,
        caller: &Caller,
        input: &Command,
        row: &Invitation,
        sealed: Option<Sealed>,
        now: Instant,
    ) -> Result<()>;
    fn pending(&self, creation: bool, now: Instant) -> Result<Option<Queued>>;
    fn claim(&self, key: &str, row: &Invitation) -> Result<()>;
    fn claimed(&self, receipt: &Receipt) -> Result<Option<Invitation>>;
    fn complete(&self, receipt: &Receipt, row: &Invitation) -> Result<()>;
}
pub struct Invitations<'a, R> {
    repo: &'a R,
    caller: Caller,
    now: Instant,
    write: bool,
}
fn unavailable() -> Error {
    Error::Conflict("INVITATION_UNAVAILABLE", "Invitation is unavailable".into())
}
impl<'a, R: Administration> Invitations<'a, R> {
    pub fn open(
        repo: &'a R,
        p: &Principal,
        manager: Option<Manager>,
        write: bool,
        now: Instant,
    ) -> Result<Self> {
        let caller = match manager {
            Some(m) => {
                if p.subject != m.subject || p.teacher_scope.is_some() {
                    return Err(Error::Forbidden);
                }
                let school = repo.tenant(&m.school_id)?.ok_or(Error::Forbidden)?;
                if !school.policy.active {
                    return Err(Error::Conflict("SCHOOL_SUSPENDED","School access is suspended. Account and owner support access remain available.".into()));
                }
                if write && repo.outstanding(Some(&m.school_id))?.is_some() {
                    return Err(unavailable());
                }
                if school.owner_subject_id.as_ref() != Some(&m.subject) {
                    return Err(Error::Forbidden);
                }
                Caller {
                    actor: m.staff_id,
                    subject: m.subject,
                    kind: Purpose::OwnershipTransfer,
                    school: Some(school.id),
                }
            }
            None => {
                let operator = Platform::open(repo, p)?;
                operator.access.require(&[if write {
                    "PLATFORM_INVITATION_MANAGE"
                } else {
                    "PLATFORM_INVITATION_READ"
                }])?;
                Caller {
                    actor: operator.me().id.clone(),
                    subject: p.subject.clone(),
                    kind: Purpose::CreationInvitation,
                    school: None,
                }
            }
        };
        Ok(Self {
            repo,
            caller,
            now,
            write,
        })
    }
    pub fn list(&self, mut q: Filter) -> Result<Vec<Invitation>> {
        if self.write {
            return Err(Error::Forbidden);
        }
        q.validate()?;
        if q.unresolved.is_some() {
            return Err(Error::Invalid("Invalid invitation search"));
        }
        let mut rows = self.repo.invitations(&self.caller, &q)?;
        for row in &mut rows {
            row.refresh(self.now)
        }
        Ok(rows)
    }
    fn expiry(&self) -> Result<Instant> {
        let s = self.repo.settings()?.settings;
        let transfer = self.caller.kind == Purpose::OwnershipTransfer;
        if !s.account_invitations_enabled || (!transfer && !s.creation_invitations_enabled) {
            return Err(Error::Conflict(
                "INVITATION_SENDING_PAUSED",
                "Invitation sending is paused".into(),
            ));
        }
        let days = if transfer {
            s.ownership_transfer_ttl_days
        } else {
            s.creation_invitation_ttl_days
        };
        self.now
            .checked_add_days(Days::new(days.into()))
            .ok_or(Error::Storage)
    }
    pub fn execute(&self, mut input: Command, vault: &impl Vault) -> Result<Invitation> {
        if !self.write {
            return Err(Error::Forbidden);
        }
        input.validate()?;
        let c = &self.caller;
        if let Some(saved) = self.repo.replay_invitation(c, &input)? {
            return Ok(saved);
        }
        let row = match &input {
            Command::Issue(q) => Invitation {
                id: self.repo.invitation_id(),
                revision: 1,
                email: q.email.to_lowercase(),
                locale: q.locale,
                status: State::Pending,
                expires_at: self.expiry()?,
                created_by: c.subject.clone(),
                admitted_subject_id: None,
                consumed_by: None,
                school_id: c.school.clone(),
                delivery: Delivery::Pending,
                delivery_version: 1,
                delivery_failure: None,
                outgoing_owner: c.school.as_ref().map(|_| c.subject.clone()),
                retain_outgoing_staff: q.retain_outgoing_staff,
                created_at: self.now,
                expired: false,
                onboarding_completed: false,
            },
            Command::Act(q) => {
                let mut row = self
                    .repo
                    .invitation(&q.id, c.kind)?
                    .filter(|r| r.status == State::Pending && r.school_id == c.school)
                    .ok_or_else(unavailable)?;
                if row.revision != q.revision {
                    return Err(Error::Conflict(
                        "ADMIN_REVISION_CONFLICT",
                        "Invitation changed. Reload before saving.".into(),
                    ));
                }
                if q.action == Action::Revoke {
                    row.revoke()
                } else {
                    row.expires_at = self.expiry()?;
                    row.delivery = Delivery::Pending;
                    row.delivery_version += 1;
                    row.delivery_failure = None;
                    row.admitted_subject_id = None;
                    row.revision += 1;
                }
                row.refresh(self.now);
                row
            }
        };
        let token = if row.status == State::Pending {
            Some(vault.seal(&format!("administration:{}", row.id))?)
        } else {
            None
        };
        self.repo
            .write_invitation(c, &input, &row, token, self.now)?;
        Ok(row)
    }
}
pub fn claim(repo: &impl Administration, vault: &impl Vault, now: Instant) -> Result<Option<Work>> {
    let settings = repo.settings()?.settings;
    if !settings.account_invitations_enabled {
        return Ok(None);
    }
    let Some(Queued {
        key,
        mut row,
        envelope,
        kind,
    }) = repo.pending(settings.creation_invitations_enabled, now)?
    else {
        return Ok(None);
    };
    if row.status != State::Pending || row.delivery != Delivery::Pending || row.expires_at <= now {
        return Err(Error::Storage);
    }
    let token = vault.open(&format!("administration:{}", row.id), &envelope)?;
    row.record_delivery(Delivery::Uncertain)?;
    repo.claim(&key, &row)?;
    Ok(Some(Work {
        id: row.id,
        version: row.delivery_version,
        message: Message {
            idempotency_key: key,
            kind,
            email: row.email,
            locale: row.locale,
            token,
            expires_at: row.expires_at,
        },
    }))
}
pub fn complete(repo: &impl InvitationStore, receipt: Receipt) -> Result<()> {
    let Some(mut row) = repo.claimed(&receipt)? else {
        return Ok(());
    };
    if row.id != receipt.id
        || row.status != State::Pending
        || row.delivery != Delivery::Uncertain
        || row.delivery_version != receipt.version
    {
        return Ok(());
    }
    row.record_delivery(receipt.result)?;
    repo.complete(&receipt, &row)
}
