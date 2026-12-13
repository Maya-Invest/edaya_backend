use crate::domain::*;

pub(in crate::domain) fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guardian {
    pub id: ActorId,
    pub school_id: SchoolId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<SubjectId>,
    pub first_name: String,
    pub last_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occupation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_full_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternative_phone: Option<String>,
    #[serde(default = "enabled")]
    pub has_access: bool,
    #[serde(default = "enabled")]
    pub email_notifications_enabled: bool,
    #[serde(default = "enabled")]
    pub sms_notifications_enabled: bool,
    #[serde(default = "enabled")]
    pub push_notifications_enabled: bool,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

// Distinguish an omitted field from an explicit null in a partial update.
#[derive(Debug, Default)]
pub enum Change<T> {
    #[default]
    Keep,
    Set(T),
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Change<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        T::deserialize(d).map(Self::Set)
    }
}
impl<T> Change<T> {
    pub(in crate::domain) fn apply(self, to: &mut T) {
        if let Self::Set(value) = self {
            *to = value;
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateGuardian {
    pub guardian_id: ActorId,
    #[serde(default)]
    pub student_notification_preferences: Vec<StudentPreference>,
    #[serde(default)]
    email_notifications_enabled: Change<bool>,
    #[serde(default)]
    sms_notifications_enabled: Change<bool>,
    #[serde(default)]
    push_notifications_enabled: Change<bool>,
    #[serde(default)]
    photo_url: Change<Option<String>>,
    #[serde(default)]
    first_name: Change<String>,
    #[serde(default)]
    last_name: Change<String>,
    #[serde(default)]
    pub has_access: Change<bool>,
    #[serde(default)]
    identifier: Change<Option<String>>,
    #[serde(default)]
    occupation: Change<Option<String>>,
    #[serde(default)]
    source_full_name: Change<Option<String>>,
    #[serde(default)]
    email: Change<Option<String>>,
    #[serde(default)]
    phone: Change<Option<String>>,
    #[serde(default)]
    alternative_phone: Change<Option<String>>,
}
impl Guardian {
    pub fn update(mut self, patch: UpdateGuardian) -> Result<Self> {
        if patch.guardian_id != self.id {
            return Err(Error::Forbidden);
        }
        patch.first_name.apply(&mut self.first_name);
        patch.last_name.apply(&mut self.last_name);
        patch.has_access.apply(&mut self.has_access);
        patch
            .email_notifications_enabled
            .apply(&mut self.email_notifications_enabled);
        patch
            .sms_notifications_enabled
            .apply(&mut self.sms_notifications_enabled);
        patch
            .push_notifications_enabled
            .apply(&mut self.push_notifications_enabled);
        patch.photo_url.apply(&mut self.photo_url);
        if let Change::Set(value) = patch.identifier {
            people::preserve_identifier(&self.identifier, value)?;
        }
        patch.occupation.apply(&mut self.occupation);
        patch.source_full_name.apply(&mut self.source_full_name);
        patch.email.apply(&mut self.email);
        patch.phone.apply(&mut self.phone);
        patch.alternative_phone.apply(&mut self.alternative_phone);
        self.validated()
    }
    pub(in crate::domain) fn validated(mut self) -> Result<Self> {
        self.first_name = self.first_name.trim().to_owned();
        self.last_name = self.last_name.trim().to_owned();
        self.identifier = people::identifier(self.identifier)?;
        self.email = self.email.map(|v| v.trim().to_lowercase());
        self.occupation = self.occupation.map(|v| v.trim().into());
        self.phone = self.phone.map(normalize_phone).transpose()?;
        self.alternative_phone = self.alternative_phone.map(normalize_phone).transpose()?;
        if self.phone.is_some() && self.phone == self.alternative_phone {
            return Err(Error::Conflict(
                "DUPLICATE_GUARDIAN_PHONE",
                "Main and alternative phone numbers must be different".into(),
            ));
        }
        if self.last_name.trim().is_empty()
            || self
                .source_full_name
                .as_ref()
                .is_some_and(|v| v.trim().is_empty())
            || [&self.phone, &self.alternative_phone, &self.occupation]
                .iter()
                .any(|v| v.as_deref().is_some_and(|s| s.trim().is_empty()))
            || self.email.as_deref().is_some_and(|s| {
                !s.split_once('@')
                    .is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@'))
                    || s.contains(char::is_whitespace)
            })
        {
            return Err(Error::Invalid("Invalid guardian profile"));
        }
        Ok(self)
    }
}
fn normalize_phone(input: String) -> Result<String> {
    let number = input.trim();
    let number = match number.strip_prefix('#') {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => format!("+{rest}"),
        _ => number.to_string(),
    };
    let compact: String = number
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '.' | '-'))
        .collect();
    let normalized = compact
        .strip_prefix("00")
        .map(|s| format!("+{s}"))
        .unwrap_or(compact);
    let digits = normalized.strip_prefix('+').unwrap_or(&normalized);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Invalid("Invalid phone number"));
    }
    Ok(normalized)
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardianLink {
    pub id: String,
    pub school_id: SchoolId,
    pub guardian_id: ActorId,
    pub student_id: StudentId,
    pub relationship: String,
    #[serde(default)]
    pub is_primary: bool,
    #[serde(default)]
    pub is_billing_contact: bool,
    #[serde(default)]
    pub legal_guardian: bool,
    #[serde(default)]
    pub can_pickup: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emergency_contact_priority: Option<u32>,
    #[serde(default = "enabled")]
    pub receives_academic_reports: bool,
    #[serde(default = "enabled")]
    pub receives_attendance_alerts: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contact_restrictions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkCommand {
    pub guardian_id: ActorId,
    pub student_id: StudentId,
    id: Option<String>,
    created_at: Option<Instant>,
    #[serde(default)]
    relationship: Change<String>,
    #[serde(default)]
    is_primary: Change<bool>,
    #[serde(default)]
    is_billing_contact: Change<bool>,
    #[serde(default)]
    legal_guardian: Change<bool>,
    #[serde(default)]
    can_pickup: Change<bool>,
    #[serde(default)]
    emergency_contact_priority: Change<Option<u32>>,
    #[serde(default)]
    receives_academic_reports: Change<bool>,
    #[serde(default)]
    receives_attendance_alerts: Change<bool>,
    #[serde(default)]
    contact_restrictions: Change<Option<String>>,
    #[serde(default)]
    notes: Change<Option<String>>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StudentPreference {
    pub student_id: StudentId,
    #[serde(default)]
    receives_academic_reports: Change<bool>,
    #[serde(default)]
    receives_attendance_alerts: Change<bool>,
}
impl GuardianLink {
    pub fn preferences(&mut self, pref: StudentPreference) {
        pref.receives_academic_reports
            .apply(&mut self.receives_academic_reports);
        pref.receives_attendance_alerts
            .apply(&mut self.receives_attendance_alerts);
    }
}
impl LinkCommand {
    pub fn resolve(
        self,
        school: &SchoolId,
        previous: Option<GuardianLink>,
        create: bool,
        now: Instant,
    ) -> Result<GuardianLink> {
        if let Some(old) = &previous
            && (&old.school_id != school
                || old.guardian_id != self.guardian_id
                || old.student_id != self.student_id)
        {
            return Err(Error::Forbidden);
        }
        let mut link = if create {
            let id = self
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(Error::Invalid("Missing guardian link ID"))?;
            let (id, created_at) = previous
                .map(|old| (old.id, old.created_at))
                .unwrap_or_else(|| (id.into(), self.created_at.unwrap_or(now)));
            GuardianLink {
                id,
                created_at,
                school_id: school.clone(),
                guardian_id: self.guardian_id,
                student_id: self.student_id,
                relationship: "parent".into(),
                is_primary: false,
                is_billing_contact: false,
                legal_guardian: false,
                can_pickup: false,
                emergency_contact_priority: None,
                receives_academic_reports: true,
                receives_attendance_alerts: true,
                contact_restrictions: None,
                notes: None,
            }
        } else {
            if self.id.is_some() || self.created_at.is_some() {
                return Err(Error::Invalid("Link identity cannot change"));
            }
            previous.ok_or(Error::Missing)?
        };
        self.relationship.apply(&mut link.relationship);
        self.is_primary.apply(&mut link.is_primary);
        self.is_billing_contact.apply(&mut link.is_billing_contact);
        self.legal_guardian.apply(&mut link.legal_guardian);
        self.can_pickup.apply(&mut link.can_pickup);
        self.emergency_contact_priority
            .apply(&mut link.emergency_contact_priority);
        self.receives_academic_reports
            .apply(&mut link.receives_academic_reports);
        self.receives_attendance_alerts
            .apply(&mut link.receives_attendance_alerts);
        self.contact_restrictions
            .apply(&mut link.contact_restrictions);
        self.notes.apply(&mut link.notes);
        link.relationship = link.relationship.trim().into();
        if link.relationship.is_empty() || link.emergency_contact_priority == Some(0) {
            return Err(Error::Invalid("Invalid guardian relationship"));
        }
        for field in [&mut link.notes, &mut link.contact_restrictions]
            .into_iter()
            .flatten()
        {
            *field = field.trim().into();
            if field.is_empty() {
                return Err(Error::Invalid("Blank guardian link value"));
            }
        }
        Ok(link)
    }
}
