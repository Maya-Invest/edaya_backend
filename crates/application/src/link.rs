use super::{invitation::Vault, people::Registry, staff::StaffWrites, teaching::TeachingWrites};
use edaya_authorization::Actor;
use edaya_domain::{
    claims::{Acceptance, Review},
    invitation::Sealed,
    link::{Status, *},
    messaging::{Language, Medium},
    platform::Effective,
    *,
};

pub trait Local {
    fn invite(&self, id: &str) -> Result<Option<Invite>>;
    fn latest(&self, kind: Kind, target: &ActorId) -> Result<Option<Invite>>;
    fn invitation_catalog(&self) -> Result<communications::Settings>;
    fn invitation_language(&self, id: &str) -> Result<Language>;
    fn create_invite(
        &self,
        row: &Invite,
        token: Sealed,
        contact: &str,
        language: communications::Locale,
    ) -> Result<()>;
    fn update_invite(&self, row: &Invite) -> Result<()>;
    fn subject_bound(&self, kind: Kind, subject: &SubjectId, id: &ActorId) -> Result<bool>;
    fn link_profile(&self, p: &Profile, owner: bool) -> Result<()>;
    fn queue_membership(&self, subject: &SubjectId) -> Result<()>;
    fn envelope(&self, id: &str) -> Result<Option<String>>;
    fn pending_guardians(&self, now: Instant) -> Result<Vec<Invite>>;
    fn elevated(&self, staff: &ActorId, now: Instant) -> Result<bool>;
}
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
fn target(repo: &impl Registry, kind: Kind, id: &ActorId, school: &SchoolId) -> Result<Person> {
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
        if !policy.account_invitations_enabled
            || !requested.unwrap_or(policy.automatic_invitations)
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
fn by_id(repo: &impl Local, actor: &Actor, id: &str) -> Result<Invite> {
    authorize(actor, "ACCESS_CONTROL_MANAGE")?;
    repo.invite(id)?
        .filter(|r| r.school_id == actor.profile().school_id)
        .ok_or(Error::Forbidden)
}
pub fn revoke(repo: &impl Local, actor: &Actor, cmd: Revoke) -> Result<Invite> {
    let mut row = by_id(repo, actor, &cmd.invitation_id)?;
    if row.status != Status::Revoked {
        row.mark_revoked()?;
        repo.update_invite(&row)?
    }
    Ok(row.public())
}

fn recipient(repo: &impl Registry, row: &Invite) -> Result<Person> {
    target(repo, row.kind, &row.target_id, &row.school_id).map_err(|e| match e {
        Error::Forbidden => Error::Conflict(
            "INVITATION_TARGET_NOT_FOUND",
            "Invitation target not found in school".into(),
        ),
        other => other,
    })
}
pub fn review(
    repo: &impl Registry,
    id: &str,
    digest: bool,
    now: Instant,
) -> Result<Option<Review>> {
    let Some(row) = repo.invite(id)? else {
        return Ok(None);
    };
    if digest && (row.status != Status::Pending || row.expires_at <= now) {
        return Ok(None);
    }
    row.usable(now)?;
    let school = repo.school_info()?;
    if school.id != row.school_id {
        return Err(Error::Forbidden);
    }
    if !digest && row.status == Status::Pending && recipient(repo, &row)?.subject().is_some() {
        return Err(Error::Conflict(
            "INVITATION_TARGET_UNAVAILABLE",
            "The invited profile is unavailable".into(),
        ));
    }
    let privileged = row.kind == Kind::Staff
        && (school.pending_owner_staff_id.as_ref() == Some(&row.target_id)
            || repo.elevated(&row.target_id, now)?);
    let kind = match row.kind {
        Kind::Guardian => "guardian",
        Kind::Staff => "staff",
        Kind::Teacher => "teacher",
        _ => return Ok(None),
    };
    Ok(Some(Review {
        id: row.id,
        school_id: Some(school.id),
        school_name: school.name,
        version: 1,
        kind,
        channel: if row.contact_channel == Medium::Email {
            "email"
        } else {
            "phone"
        },
        masked_contact: mask(&row.contact_value),
        value: row.contact_value,
        expires_at: row.expires_at.timestamp_millis(),
        accepted_subject_id: row.accepted_subject_id,
        privileged,
    }))
}

pub fn accept(
    repo: &(impl StaffWrites + TeachingWrites),
    cmd: Acceptance,
    now: Instant,
) -> Result<Person> {
    if cmd.version != 1 {
        return Err(Error::Missing);
    }
    let row = repo.invite(&cmd.id)?.ok_or(Error::Missing)?;
    bind(repo, row, cmd.subject_id, now)
}

pub fn link_subject(
    repo: &(impl StaffWrites + TeachingWrites),
    actor: &Actor,
    cmd: LinkSubject,
) -> Result<Person> {
    let school = repo.school_info()?;
    actor.require_staff(&school.id)?;
    authorize(actor, "ACCESS_CONTROL_MANAGE")?;
    let mut targets = [
        (Kind::Staff, cmd.staff_member_id),
        (Kind::Teacher, cmd.teacher_id),
        (Kind::Guardian, cmd.guardian_id),
        (Kind::Student, cmd.student_id),
    ]
    .into_iter()
    .filter_map(|(kind, id)| id.map(|id| (kind, id)));
    let (Some((kind, id)), None) = (targets.next(), targets.next()) else {
        return Err(Error::Conflict(
            "LINK_ACTOR_SUBJECT_AMBIGUOUS",
            "Exactly one profile is required".into(),
        ));
    };
    // Ownership can only be claimed with the corresponding invitation.
    if kind == Kind::Staff && school.pending_owner_staff_id.as_ref() == Some(&id) {
        return Err(Error::Forbidden);
    }
    let person = if kind == Kind::Student {
        Person::Student(
            repo.registered_student(&StudentId::new(id.as_str())?)?
                .filter(|s| s.school_id == school.id)
                .ok_or(Error::Forbidden)?,
        )
    } else {
        target(repo, kind, &id, &school.id)?
    };
    let profile = Profile {
        subject_id: cmd.subject_id,
        school_id: school.id,
        kind,
        actor_id: id,
        grants: vec![],
    };
    let person = attach(repo, person, &profile, false)?;
    repo.queue_membership(&profile.subject_id)?;
    Ok(person)
}

fn bind(
    repo: &(impl StaffWrites + TeachingWrites),
    mut row: Invite,
    subject: SubjectId,
    now: Instant,
) -> Result<Person> {
    row.usable(now)?;
    let person = recipient(repo, &row)?;
    if row.status == Status::Accepted {
        if row.accepted_subject_id.as_ref() == Some(&subject) && person.subject() == Some(&subject)
        {
            return Ok(person);
        }
        return Err(Error::Conflict(
            "INVITATION_ALREADY_ACCEPTED",
            "This invitation was already used by another account".into(),
        ));
    }
    let owner = row.kind == Kind::Staff
        && repo.school_info()?.pending_owner_staff_id.as_ref() == Some(&row.target_id);
    let profile = Profile {
        subject_id: subject.clone(),
        actor_id: row.target_id.clone(),
        kind: row.kind,
        school_id: row.school_id.clone(),
        grants: vec![],
    };
    let person = attach(repo, person, &profile, owner)?;
    row.status = Status::Accepted;
    row.accepted_at = Some(now);
    row.accepted_subject_id = Some(subject);
    repo.update_invite(&row)?;
    Ok(person)
}

fn attach(
    repo: &(impl StaffWrites + TeachingWrites),
    mut person: Person,
    profile: &Profile,
    owner: bool,
) -> Result<Person> {
    if person.subject().is_some_and(|s| s != &profile.subject_id) {
        return Err(Error::Conflict(
            "ACTOR_SUBJECT_ALREADY_LINKED",
            "The profile is already linked to a different account".into(),
        ));
    }
    if repo.subject_bound(profile.kind, &profile.subject_id, &profile.actor_id)? {
        return Err(Error::Conflict(
            "SUBJECT_ID_ALREADY_LINKED",
            "This subject already has a profile of this kind".into(),
        ));
    }
    person.bind(profile.subject_id.clone());
    match &person {
        Person::Staff(m) => repo.store_member(m)?,
        Person::Teacher(t) => repo.update_teacher(t)?,
        Person::Guardian(g) => repo.save_guardian(g)?,
        Person::Student(s) => repo.update_student(s)?,
    }
    repo.link_profile(profile, owner)?;
    Ok(person)
}
pub fn list(repo: &impl Registry, q: &Inbox, now: Instant) -> Result<Vec<SessionInvite>> {
    let school = repo.school_info()?;
    let mut output = vec![];
    for r in repo.pending_guardians(now)? {
        if !r.matches(&q.addresses) || r.school_id != school.id || r.kind != Kind::Guardian {
            continue;
        }
        let invitee_name = repo
            .registered_guardian(&r.target_id)?
            .map(|g| format!("{} {}", g.first_name, g.last_name))
            .unwrap_or_else(|| "Guardian".into());
        output.push(SessionInvite {
            id: r.id,
            school_name: school.name.clone(),
            expires_at: r.expires_at,
            kind: r.kind,
            status: r.status,
            contact_channel: r.contact_channel,
            invitee_name,
        })
    }
    Ok(output)
}
pub fn accept_guardian(
    repo: &(impl StaffWrites + TeachingWrites),
    subject: &SubjectId,
    q: Inbox,
    now: Instant,
) -> Result<Person> {
    let id = q.id.ok_or(Error::Missing)?;
    let row = repo
        .invite(&id)?
        .filter(|r| r.kind == Kind::Guardian && r.matches(&q.addresses))
        .ok_or(Error::Missing)?;
    if q.selected.as_ref() == Some(&row.school_id)
        && q.kind.is_some()
        && (q.kind != Some(Kind::Guardian) || q.actor.as_ref() != Some(&row.target_id))
    {
        return Err(Error::Conflict(
            "SUBJECT_ALREADY_LINKED",
            "This account is already linked to a school actor".into(),
        ));
    }
    bind(repo, row, subject.clone(), now)
}

pub fn claim(
    repo: &impl Registry,
    id: &str,
    vault: &dyn Vault,
    now: Instant,
) -> Result<Option<Mail>> {
    let Some(mut r) = repo.invite(id)? else {
        return Ok(None);
    };
    if r.status != Status::Pending || r.delivery_status != Delivery::Queued {
        return Ok(None);
    }
    if r.expires_at <= now {
        r.status = Status::Expired;
        repo.update_invite(&r)?;
        return Ok(None);
    }
    let invitee = match recipient(repo, &r) {
        Ok(p) if p.subject().is_none() => p.name(),
        Ok(_) | Err(Error::Conflict("INVITATION_TARGET_NOT_FOUND", _)) => {
            r.delivery_status = Delivery::Skipped;
            repo.update_invite(&r)?;
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    if r.contact_channel == Medium::Phone {
        let catalog = repo.invitation_catalog()?;
        let permitted = catalog.phone_policy.as_ref().map_or(
            catalog.invitation_sms_enabled && r.phone_method == Some(PhoneMethod::Sms),
            |p| {
                r.phone_method
                    .is_some_and(|m| p.invitation.allowed.contains(&m))
            },
        );
        if !permitted {
            r.delivery_status = Delivery::Skipped;
            repo.update_invite(&r)?;
            return Ok(None);
        }
    }
    let token = vault.open(id, &repo.envelope(id)?.ok_or(Error::Storage)?)?;
    r.delivery_status = Delivery::Uncertain;
    repo.update_invite(&r)?;
    Ok(Some(Mail {
        invitation_id: r.id,
        invitee_name: invitee,
        actor_kind: r.kind,
        token,
        school_name: repo.school_info()?.name,
        destination: r.contact_value,
        locale: repo.invitation_language(id)?,
        phone_method: r.phone_method,
        contact_channel: r.contact_channel,
        expires_at: r.expires_at,
    }))
}
pub fn complete(repo: &impl Local, c: Completion) -> Result<()> {
    let Some(mut row) = repo.invite(&c.id)? else {
        return Ok(());
    };
    if row.status == Status::Pending
        && row.delivery_status == Delivery::Uncertain
        && c.result != Delivery::Queued
    {
        row.delivery_status = c.result;
        repo.update_invite(&row)?;
    }
    Ok(())
}
