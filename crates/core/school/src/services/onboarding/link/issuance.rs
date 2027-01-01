use super::*;

pub struct Issuer<'a> {
    pub vault: &'a dyn Vault,
    pub policy: Option<&'a Effective>,
    pub methods: communications::DeliveryMethods,
    pub now: Instant,
}
pub fn contact_key(vault: &dyn Vault, medium: Medium, address: &str) -> Result<String> {
    let kind = match medium {
        Medium::Email => "email",
        Medium::Phone => "phone",
    };
    vault.digest(&format!("contact:{kind}:{address}"))
}
pub(super) fn target(
    repo: &impl Registry,
    kind: Kind,
    id: &ActorId,
    school: &SchoolId,
) -> Result<Person> {
    match kind {
        Kind::Guardian => repo
            .registered_guardian(id)?
            .filter(|r| &r.school_id == school)
            .map(Person::Guardian),
        Kind::Staff => repo
            .staff(id)?
            .filter(|r| &r.school_id == school && r.account_kind == "human")
            .map(Person::Staff),
        Kind::Teacher => repo
            .teachers(Some(id))?
            .into_iter()
            .find(|r| &r.id == id && &r.school_id == school)
            .map(Person::Teacher),
        Kind::Student => return Err(Error::Invalid("Unsupported invitation kind")),
    }
    .ok_or(Error::Forbidden)
}
pub fn authorize(actor: &Actor, permission: &str) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant(permission) {
        return Err(Error::Forbidden);
    }
    Ok(())
}
fn required() -> Error {
    Error::Conflict(
        "INVITATION_CONTACT_REQUIRED",
        "Select a deliverable invitation contact".into(),
    )
}
impl Issuer<'_> {
    pub fn schedule(
        &self,
        repo: &impl Registry,
        actor: &Actor,
        kind: Kind,
        id: &ActorId,
        email: Option<&str>,
        requested: Option<bool>,
    ) -> Result<()> {
        let Some(policy) = self.policy else {
            return Ok(());
        };
        // Teachers are invited separately. An automatic send here would leave
        // the first email with a revoked link when the explicit send follows.
        let automatic =
            policy.automatic_invitations && matches!(kind, Kind::Staff | Kind::Guardian);
        if !policy.account_invitations_enabled
            || !requested.unwrap_or(automatic)
            || !actor.school_grant("ACCESS_CONTROL_MANAGE")
        {
            return Ok(());
        }
        if let Some(contact_value) = email.and_then(|e| normalize(Medium::Email, e)) {
            self.issue(
                repo,
                actor,
                Send {
                    kind,
                    target_id: id.clone(),
                    locale: None,
                    contact_channel: Some(Medium::Email),
                    contact_value,
                    phone_method: None,
                },
            )?;
        }
        Ok(())
    }
    pub fn issue(&self, repo: &impl Registry, actor: &Actor, cmd: Send) -> Result<Invite> {
        authorize(actor, "ACCESS_CONTROL_MANAGE")?;
        let p = actor.profile();
        let policy = self
            .policy
            .filter(|v| v.school_id == p.school_id && v.active)
            .ok_or(Error::Forbidden)?;
        if !policy.account_invitations_enabled {
            return Err(Error::Conflict(
                "method_unavailable",
                "Invitations are disabled".into(),
            ));
        }
        let kind = cmd.kind;
        let who = target(repo, kind, &cmd.target_id, &p.school_id)?;
        if who.subject().is_some() {
            return Err(Error::Conflict(
                "ACTOR_ALREADY_LINKED",
                "This profile is already linked to an auth account".into(),
            ));
        }
        let channel = cmd.contact_channel.unwrap_or(Medium::Email);
        let value = normalize(channel, &cmd.contact_value).ok_or_else(required)?;
        let catalog = repo.invitation_catalog()?;
        if catalog.school_id != p.school_id {
            return Err(Error::Forbidden);
        }
        let mut selected = None;
        if channel == Medium::Phone {
            let options = self.methods.invitations(&catalog);
            selected = cmd.phone_method.or_else(|| options.first().copied());
            if selected.is_none_or(|m| !options.contains(&m)) {
                return Err(Error::Conflict(
                    "method_unavailable",
                    "Selected invitation delivery method is unavailable".into(),
                ));
            }
        } else if !self.methods.email || cmd.phone_method.is_some() {
            return Err(Error::Conflict(
                "method_unavailable",
                "Selected invitation delivery method is unavailable".into(),
            ));
        }
        // Imported guardians start without access. Inviting one is the decision to
        // open it, otherwise the accepted account could not enter. Access that is
        // closed again after the invitation stays closed.
        if let Person::Guardian(guardian) = &who
            && !guardian.has_access
        {
            let mut open = guardian.clone();
            open.has_access = true;
            repo.save_guardian(&open)?;
        }
        if let Some(mut previous) = repo.latest(kind, &cmd.target_id)?
            && matches!(previous.status, Status::Pending | Status::ReissueRequired)
        {
            previous.mark_revoked()?;
            repo.update_invite(&previous)?;
        }
        let row = Invite {
            id: repo.generate_id(),
            school_id: p.school_id.clone(),
            kind,
            target_id: cmd.target_id,
            contact_channel: channel,
            phone_method: selected,
            contact_value: value,
            delivery_status: Delivery::Queued,
            status: Status::Pending,
            created_by_staff_id: p.actor_id.clone(),
            created_at: self.now,
            last_sent_at: Some(self.now),
            accepted_at: None,
            accepted_subject_id: None,
            expires_at: self
                .now
                .checked_add_days(chrono::Days::new(policy.account_invitation_ttl_days.into()))
                .ok_or(Error::Storage)?,
        };
        let digest = contact_key(self.vault, channel, &row.contact_value)?;
        repo.create_invite(
            &row,
            self.vault.seal(&row.id)?,
            &digest,
            catalog.default_locale,
        )?;
        Ok(row.public())
    }
    pub fn resend(&self, repo: &impl Registry, actor: &Actor, cmd: Resend) -> Result<Invite> {
        let previous = by_id(repo, actor, &cmd.invitation_id)?;
        if previous.status == Status::Accepted {
            return Err(Error::Conflict(
                "INVITATION_ALREADY_ACCEPTED",
                "This invitation has already been accepted".into(),
            ));
        }
        if previous.status == Status::Revoked
            || repo
                .latest(previous.kind, &previous.target_id)?
                .is_none_or(|r| r.id != previous.id)
        {
            return Err(Error::Conflict(
                "INVITATION_STALE_TRANSITION",
                "Refresh the latest invitation before reissuing it".into(),
            ));
        }
        let channel = cmd.contact_channel.unwrap_or(previous.contact_channel);
        if channel != previous.contact_channel && cmd.contact_value.is_none() {
            return Err(required());
        }
        self.issue(
            repo,
            actor,
            Send {
                kind: previous.kind,
                target_id: previous.target_id,
                locale: cmd.locale,
                contact_channel: Some(channel),
                phone_method: cmd
                    .phone_method
                    .or(previous.phone_method.filter(|_| channel == Medium::Phone)),
                contact_value: cmd.contact_value.unwrap_or(previous.contact_value),
            },
        )
    }
}
