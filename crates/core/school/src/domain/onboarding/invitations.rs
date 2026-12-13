use super::*;

pub(super) fn member(
    id: ActorId,
    school_id: SchoolId,
    first_name: String,
    last_name: String,
    email: Option<String>,
    identifier: Option<String>,
    created_at: Instant,
) -> Result<StaffMember> {
    StaffMember {
        id,
        school_id,
        first_name,
        last_name,
        identifier: people::identifier(identifier)?,
        email,
        subject_id: None,
        phone: None,
        notification_email: None,
        notification_phone: None,
        name: None,
        short_name: None,
        photo_url: None,
        account_kind: "human".into(),
        service_id: None,
        created_by_subject_id: None,
        service_elevated: false,
        is_active: true,
        onboarding_wizard_completed_at: None,
        onboarding_max_reached_step: None,
        profile_role: None,
        created_at,
    }
    .validated()
}
pub fn check_invites(rows: &mut [Invite], roles: &Roles, owner: Option<&str>) -> Result<()> {
    let mut emails = HashSet::new();
    for row in rows {
        row.email = row.email.trim().to_lowercase();
        if !roles.contains_key(&row.role) {
            return Err(conflict("STAFF_INVITE_INVALID_ROLE"));
        }
        if !row.email.split_once('@').is_some_and(|(user, domain)| {
            !user.is_empty()
                && !domain.contains('@')
                && domain
                    .split_once('.')
                    .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
        }) || row.email.contains(char::is_whitespace)
        {
            return Err(conflict("STAFF_INVITE_INVALID_EMAIL"));
        }
        if !emails.insert(row.email.clone()) {
            return Err(conflict("STAFF_INVITE_DUPLICATE_EMAIL"));
        }
        if owner.is_some_and(|e| e.trim().eq_ignore_ascii_case(&row.email)) {
            return Err(conflict("STAFF_INVITE_OWNER_EMAIL"));
        }
    }
    Ok(())
}
impl Invite {
    pub fn member(&self, id: ActorId, school: SchoolId, now: Instant) -> Result<StaffMember> {
        let mut words = self
            .email
            .split('@')
            .next()
            .unwrap_or_default()
            .split(['.', '_', '+', '-'])
            .filter(|s| !s.is_empty());
        let cap = |s: &str| {
            let mut c = s.chars();
            c.next().map_or("-".into(), |first| {
                format!("{}{}", first.to_uppercase(), c.as_str())
            })
        };
        let first = cap(words.next().unwrap_or("Invité"));
        let last = cap(&words.collect::<Vec<_>>().join(" "));
        let mut row = member(
            id,
            school,
            first,
            last,
            Some(self.email.clone()),
            self.identifier.clone(),
            now,
        )?;
        row.profile_role = Some(self.role.clone());
        Ok(row)
    }
}
