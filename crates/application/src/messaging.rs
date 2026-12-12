use super::Profiles;
use edaya_authorization::Actor;
use edaya_domain::{messaging::*, *};

pub trait Devices: Profiles {
    fn install(
        &self,
        p: &Profile,
        device: &Installation,
        token: Option<&str>,
        now: Instant,
    ) -> Result<()>;
}
pub fn device(
    repo: &impl Devices,
    actor: &Actor,
    device: Installation,
    token: Option<String>,
    now: Instant,
) -> Result<()> {
    let p = actor.profile();
    if p.kind == Kind::Staff
        && (!actor.school_grant("PERSONAL_COMMUNICATIONS_READ")
            || repo
                .staff(&p.actor_id)?
                .is_none_or(|m| m.account_kind != "human"))
    {
        return Err(Error::Forbidden);
    }
    device.validate()?;
    if let Some(ref token) = token {
        if token.trim().is_empty() {
            return Err(Error::Invalid("Invalid device token"));
        }
        if device.app_id != p.kind || device.installation_id.trim().is_empty() {
            return Err(Error::Conflict(
                "PUSH_DEVICE_PROFILE_MISMATCH",
                "The app must match the selected profile".into(),
            ));
        }
    }
    repo.install(p, &device, token.as_deref().map(str::trim), now)
}

pub fn account(actor: &Actor) -> Result<Account> {
    let p = actor.profile();
    if !matches!(p.kind, Kind::Guardian | Kind::Teacher) {
        return Err(Error::Forbidden);
    }
    Ok(Account {
        school_id: p.school_id.clone(),
        subject_id: p.subject_id.clone(),
        kind: p.kind,
        profile_id: p.actor_id.clone(),
    })
}
pub trait Messaging {
    fn preferences(&self, account: &Account) -> Result<Option<Settings>>;
    fn save_preferences(&self, account: &Account, settings: &Settings) -> Result<()>;
    fn reserve(&self, account: &Account, input: Start, now: Instant) -> Result<Option<Challenge>>;
    fn confirm(
        &self,
        account: &Account,
        input: Confirm,
        now: Instant,
    ) -> Result<Option<(Medium, String)>>;
}
pub fn run(
    repo: &impl Messaging,
    subject: &SubjectId,
    op: Operation,
    now: Instant,
) -> Result<Outcome> {
    let Operation {
        account,
        primary,
        action,
    } = op;
    if *subject != account.subject_id || !matches!(account.kind, Kind::Guardian | Kind::Teacher) {
        return Err(Error::Forbidden);
    }
    let mut settings = repo.preferences(&account)?.unwrap_or_default();
    match action {
        Action::Read => (),
        Action::Update(q) => {
            settings.apply(q, &primary)?;
            repo.save_preferences(&account, &settings)?
        }
        Action::Start(mut q) => {
            q.normalize()?;
            let pending = repo.reserve(&account, q, now)?.ok_or_else(|| {
                Error::Conflict(
                    "rate_limited",
                    "Please wait before requesting another code".into(),
                )
            })?;
            return Ok(Outcome::Pending(pending));
        }
        Action::Confirm(q) => {
            q.validate()?;
            // Failed proofs spend an attempt even when the public request returns an error.
            let Some((kind, value)) = repo.confirm(&account, q, now)? else {
                return Ok(Outcome::Rejected);
            };
            settings.verify(kind, value);
            repo.save_preferences(&account, &settings)?
        }
    }
    Ok(Outcome::Preferences(Preferences {
        settings,
        primary_email: primary.email,
        primary_phone: primary.phone,
        methods: primary.methods,
        default_method: primary.default_method,
    }))
}
