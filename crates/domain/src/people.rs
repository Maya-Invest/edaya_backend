use super::{
    family::{Change, Guardian, enabled},
    *,
};
use unicode_normalization::UnicodeNormalization;

pub(crate) fn optional_instant<S: serde::Serializer>(
    at: &Option<Instant>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    match at {
        Some(v) => serialize_instant(v, serializer),
        None => serializer.serialize_none(),
    }
}
pub(crate) fn identifier(value: Option<String>) -> Result<Option<String>> {
    let Some(value) = value else { return Ok(None) };
    let normalized = value.nfkc().collect::<String>().trim().to_ascii_uppercase();
    if normalized.is_empty() {
        return Ok(None);
    }
    if normalized.len() > 20
        || normalized
            .split('-')
            .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(Error::Invalid("Invalid identifier"));
    }
    Ok(Some(normalized))
}

pub(crate) fn preserve_identifier(old: &Option<String>, next: Option<String>) -> Result<()> {
    if *old != identifier(next)? {
        return Err(Error::Conflict(
            "IDENTIFIER_CORRECTION_REQUIRED",
            "Use the identifier correction command".into(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegisterStudent {
    pub request_id: String,
    pub school_id: SchoolId,
    pub id: Option<StudentId>,
    first_name: String,
    last_name: String,
    global_identifier: Option<String>,
    source_full_name: Option<String>,
    gender: Option<String>,
    birth_date: Option<Instant>,
    place_of_birth: Option<String>,
    nationality: Option<String>,
    identifier: Option<String>,
    photo_attachment_id: Option<String>,
    enrollment_date: Option<Instant>,
    created_at: Option<Instant>,
}
impl RegisterStudent {
    pub fn make(self, id: StudentId, now: Instant) -> Result<Student> {
        if self.photo_attachment_id.is_some() {
            return Err(Error::Invalid("An approved portrait is required"));
        }
        Student {
            id,
            school_id: self.school_id,
            first_name: self.first_name,
            last_name: self.last_name,
            global_identifier: self.global_identifier,
            source_full_name: self.source_full_name,
            gender: self.gender,
            birth_date: self.birth_date,
            place_of_birth: self.place_of_birth,
            nationality: self.nationality,
            identifier: identifier(self.identifier)?,
            photo_url: None,
            photo_attachment_id: None,
            subject_id: None,
            status: "active".into(),
            enrollment_date: self.enrollment_date,
            created_at: Some(self.created_at.unwrap_or(now)),
        }
        .validated()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegisterGuardian {
    pub request_id: String,
    pub school_id: SchoolId,
    pub id: Option<ActorId>,
    pub send_account_invitation: Option<bool>,
    first_name: String,
    last_name: String,
    source_full_name: Option<String>,
    occupation: Option<String>,
    identifier: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    alternative_phone: Option<String>,
    photo_url: Option<String>,
    subject_id: Option<SubjectId>,
    created_at: Option<Instant>,
    #[serde(default = "enabled")]
    has_access: bool,
    #[serde(default = "enabled")]
    email_notifications_enabled: bool,
    #[serde(default = "enabled")]
    sms_notifications_enabled: bool,
    #[serde(default = "enabled")]
    push_notifications_enabled: bool,
}
impl RegisterGuardian {
    pub fn make(self, id: ActorId, now: Instant) -> Result<Guardian> {
        if self.subject_id.is_some() {
            return Err(Error::Forbidden);
        }
        if self.photo_url.is_some() {
            return Err(Error::Invalid("An approved portrait is required"));
        }
        Guardian {
            id,
            school_id: self.school_id,
            first_name: self.first_name,
            last_name: self.last_name,
            source_full_name: self.source_full_name,
            occupation: self.occupation,
            identifier: self.identifier,
            email: self.email,
            phone: self.phone,
            alternative_phone: self.alternative_phone,
            photo_url: None,
            subject_id: None,
            created_at: self.created_at.unwrap_or(now),
            has_access: self.has_access,
            email_notifications_enabled: self.email_notifications_enabled,
            sms_notifications_enabled: self.sms_notifications_enabled,
            push_notifications_enabled: self.push_notifications_enabled,
        }
        .validated()
    }
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateStudent {
    pub student_id: StudentId,
    #[serde(default)]
    first_name: Change<String>,
    #[serde(default)]
    last_name: Change<String>,
    #[serde(default)]
    source_full_name: Change<Option<String>>,
    #[serde(default)]
    global_identifier: Change<Option<String>>,
    #[serde(default)]
    identifier: Change<Option<String>>,
    #[serde(default)]
    gender: Change<Option<String>>,
    #[serde(default)]
    birth_date: Change<Option<Instant>>,
    #[serde(default)]
    place_of_birth: Change<Option<String>>,
    #[serde(default)]
    nationality: Change<Option<String>>,
    #[serde(default)]
    enrollment_date: Change<Option<Instant>>,
    #[serde(default)]
    subject_id: Change<Option<SubjectId>>,
}

impl Student {
    fn validated(mut self) -> Result<Self> {
        self.first_name = self.first_name.trim().into();
        self.last_name = self.last_name.trim().into();
        for field in [
            &mut self.gender,
            &mut self.global_identifier,
            &mut self.place_of_birth,
            &mut self.nationality,
        ]
        .into_iter()
        .flatten()
        {
            *field = field.trim().into();
            if field.is_empty() {
                return Err(Error::Invalid("Blank student field"));
            }
        }
        if self.first_name.is_empty()
            || self.last_name.is_empty()
            || self
                .source_full_name
                .as_ref()
                .is_some_and(|s| s.trim().is_empty())
            || self.gender.as_deref().is_some_and(|g| {
                !matches!(g, "M" | "F" | "Male" | "Female" | "Masculin" | "Féminin")
            })
        {
            return Err(Error::Invalid("Invalid student profile"));
        }
        Ok(self)
    }
    pub fn update(mut self, patch: UpdateStudent) -> Result<Self> {
        if patch.student_id != self.id
            || matches!(patch.subject_id, Change::Set(v) if v!=self.subject_id)
        {
            return Err(Error::Forbidden);
        }
        if let Change::Set(v) = patch.identifier {
            preserve_identifier(&self.identifier, v)?
        }
        patch.first_name.apply(&mut self.first_name);
        patch.last_name.apply(&mut self.last_name);
        patch.birth_date.apply(&mut self.birth_date);
        patch.enrollment_date.apply(&mut self.enrollment_date);
        patch.gender.apply(&mut self.gender);
        patch.global_identifier.apply(&mut self.global_identifier);
        patch.nationality.apply(&mut self.nationality);
        patch.place_of_birth.apply(&mut self.place_of_birth);
        patch.source_full_name.apply(&mut self.source_full_name);
        self.validated()
    }
    pub fn set_status(mut self, next: String) -> Result<Self> {
        if !matches!(
            next.as_str(),
            "active" | "inactive" | "graduated" | "archived"
        ) {
            return Err(Error::Invalid("Invalid student status"));
        }
        if self.status == "graduated" && next != "graduated" {
            return Err(Error::Conflict(
                "GRADUATED_STUDENT_STATUS_RESTRICTED",
                format!(
                    "Student {} cannot leave graduated status through profile update",
                    self.id
                ),
            ));
        }
        self.status = next;
        Ok(self)
    }
}
