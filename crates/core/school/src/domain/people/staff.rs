use crate::domain::{
    academics::catalog::StaffMember,
    people::family::{Change, enabled},
    *,
};
use crate::domain::{academics::teaching, read_models::directory};

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Roster,
    Name,
    Role,
    Classes,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub q: String,
    pub sort: Sort,
    pub sort_dir: directory::Direction,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Register {
    pub school_id: SchoolId,
    pub request_id: String,
    pub id: Option<ActorId>,
    pub send_account_invitation: Option<bool>,
    first_name: String,
    last_name: String,
    identifier: Option<String>,
    name: Option<String>,
    short_name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    photo_url: Option<String>,
    notification_email: Option<String>,
    notification_phone: Option<String>,
    subject_id: Option<SubjectId>,
    account_kind: Option<String>,
    service_id: Option<String>,
    created_by_subject_id: Option<SubjectId>,
    #[serde(default)]
    service_elevated: bool,
    #[serde(default = "enabled")]
    is_active: bool,
    onboarding_wizard_completed_at: Option<Instant>,
    onboarding_max_reached_step: Option<u8>,
    profile_role: Option<String>,
    created_at: Option<Instant>,
}
impl Register {
    pub fn create(self, id: ActorId, now: Instant) -> Result<StaffMember> {
        if self.account_kind.as_deref().unwrap_or("human") != "human"
            || self.service_id.is_some()
            || self.subject_id.is_some()
            || self.created_by_subject_id.is_some()
            || self.service_elevated
        {
            return Err(Error::Forbidden);
        }
        if self.photo_url.is_some() {
            return Err(teaching::invalid_photo());
        }
        StaffMember {
            id,
            school_id: self.school_id,
            first_name: self.first_name,
            last_name: self.last_name,
            identifier: people::identifier(self.identifier)?,
            name: self.name,
            short_name: self.short_name,
            photo_url: None,
            email: self.email,
            phone: self.phone,
            notification_email: self.notification_email,
            notification_phone: self.notification_phone,
            account_kind: "human".into(),
            subject_id: None,
            service_elevated: false,
            service_id: None,
            created_by_subject_id: None,
            is_active: self.is_active,
            onboarding_wizard_completed_at: self.onboarding_wizard_completed_at,
            onboarding_max_reached_step: self.onboarding_max_reached_step,
            profile_role: self.profile_role,
            created_at: self.created_at.unwrap_or(now),
        }
        .validated()
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    pub staff_id: ActorId,
    #[serde(default)]
    first_name: Change<String>,
    #[serde(default)]
    last_name: Change<String>,
    #[serde(default)]
    identifier: Change<Option<String>>,
    #[serde(default)]
    email: Change<Option<String>>,
    #[serde(default)]
    phone: Change<Option<String>>,
    #[serde(default)]
    photo_url: Change<Option<String>>,
    #[serde(default)]
    profile_role: Change<Option<String>>,
}

impl StaffMember {
    pub(in crate::domain) fn validated(mut self) -> Result<Self> {
        self.first_name = self.first_name.trim().into();
        self.last_name = self.last_name.trim().into();
        if self.first_name.is_empty()
            || self.last_name.is_empty()
            || self
                .onboarding_max_reached_step
                .is_some_and(|s| !(1..=4).contains(&s))
        {
            return Err(Error::Invalid("Invalid staff profile"));
        }
        for value in [
            &mut self.name,
            &mut self.email,
            &mut self.phone,
            &mut self.notification_email,
            &mut self.notification_phone,
            &mut self.profile_role,
        ]
        .into_iter()
        .flatten()
        {
            *value = value.trim().into();
            if value.is_empty() {
                return Err(Error::Invalid("Invalid staff field"));
            }
        }
        if self
            .profile_role
            .as_ref()
            .is_some_and(|s| s.encode_utf16().count() > 80)
        {
            return Err(Error::Invalid("Invalid staff role"));
        }
        Ok(self)
    }
    pub fn edit(mut self, q: Edit) -> Result<Self> {
        if self.id != q.staff_id {
            return Err(Error::Forbidden);
        }
        q.first_name.apply(&mut self.first_name);
        q.last_name.apply(&mut self.last_name);
        q.email.apply(&mut self.email);
        q.phone.apply(&mut self.phone);
        q.profile_role.apply(&mut self.profile_role);
        if let Change::Set(v) = q.identifier {
            people::preserve_identifier(&self.identifier, v)?
        }
        q.photo_url.apply(&mut self.photo_url);
        self.validated()
    }
    pub fn owner(&self, school: &School) -> bool {
        school.id == self.school_id
            && self.subject_id.is_some()
            && self.subject_id == school.owner_subject_id
    }
    pub fn change_status(mut self, school: &School, active: bool) -> Result<Self> {
        if self.is_active && !active && self.owner(school) {
            return Err(Error::Conflict(
                "SCHOOL_OWNER_DEACTIVATION_BLOCKED",
                "Transfer school ownership before deactivating the owner".into(),
            ));
        }
        self.is_active = active;
        Ok(self)
    }
    pub fn removable(&self, school: &School, dependencies: bool) -> Result<()> {
        if self.owner(school) {
            return Err(Error::Conflict(
                "SCHOOL_OWNER_DELETE_BLOCKED",
                "Transfer school ownership before deleting the owner".into(),
            ));
        }
        if dependencies {
            return Err(Error::Conflict(
                "STAFF_MEMBER_HAS_DEPENDENCIES",
                format!(
                    "Cannot delete staff member {}: dependent records still exist",
                    self.id
                ),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Assignment {
    pub id: String,
    pub staff_id: ActorId,
    pub academic_year_id: YearId,
    pub responsibility: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<OfferingId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assessment_id: Option<String>,
    #[serde(serialize_with = "people::optional_instant")]
    pub created_at: Option<Instant>,
}
impl Assignment {
    pub fn normalize(&mut self, required: Option<&str>, now: Instant) -> Result<()> {
        self.id = self.id.trim().into();
        self.responsibility = self.responsibility.trim().into();
        self.created_at.get_or_insert(now);
        if self.id.is_empty() || self.responsibility.is_empty() {
            return Err(Error::Invalid("Invalid staff assignment"));
        }
        let kind = self.target_kind()?;
        if required.is_some_and(|r| r != kind) {
            return Err(Error::Invalid("Invalid staff assignment target"));
        }
        let mut seen = std::collections::HashSet::new();
        self.permissions.retain(|p| seen.insert(p.clone()));
        Ok(())
    }
    pub fn target_kind(&self) -> Result<&'static str> {
        match (
            &self.class_group_id,
            &self.class_subject_id,
            &self.lesson_session_id,
            &self.assessment_id,
        ) {
            (Some(_), None, None, None) => Ok("class_group"),
            (None, Some(_), None, None) => Ok("class_subject"),
            (None, None, Some(_), None) => Ok("lesson_session"),
            (None, None, None, Some(_)) => Ok("assessment"),
            _ => Err(Error::Invalid(
                "A StaffAssignment must target exactly one of: classGroupId, classSubjectId, lessonSessionId, or assessmentId",
            )),
        }
    }
}
/// Target kinds allowed by the pinned school permission catalog.
pub fn permits(permission: &str, target: &str) -> bool {
    match permission {
        "ACADEMIC_PROGRAM_READ" | "ACADEMIC_PROGRAM_MANAGE" | "REPORT_CARD_COMMENT" => {
            matches!(target, "class_group" | "class_subject")
        }
        "STUDENT_READ"
        | "STUDENT_MANAGE"
        | "STUDENT_HEALTH_READ"
        | "STUDENT_HEALTH_UPDATE"
        | "STUDENT_NOTE_MANAGE"
        | "STUDENT_NOTE_READ"
        | "PARENT_READ"
        | "ENROLLMENT_READ"
        | "ENROLLMENT_MANAGE"
        | "DISCIPLINE_READ"
        | "DISCIPLINE_MANAGE"
        | "DISCIPLINE_VALIDATE"
        | "ATTENDANCE_READ"
        | "ATTENDANCE_MANAGE"
        | "ATTENDANCE_VALIDATE"
        | "GRADE_VALIDATE"
        | "REPORT_CARD_READ"
        | "REPORT_CARD_GENERATE"
        | "REPORT_CARD_PUBLISH"
        | "REPORT_CARD_EXPORT"
        | "REPORT_CARD_REVIEW_COMMENTS"
        | "CLASS_LOGBOOK_VALIDATE"
        | "TIMETABLE_READ"
        | "TIMETABLE_MANAGE"
        | "PAYMENT_READ"
        | "PAYMENT_RECORD"
        | "PAYMENT_ALLOCATE"
        | "PAYMENT_CANCEL"
        | "PAYMENT_REVERSE"
        | "COMMUNICATION_SEND"
        | "CLASS_READ"
        | "OVERDUE_BALANCE_READ" => matches!(target, "class_group"),
        "DISCIPLINE_CREATE"
        | "ASSESSMENT_READ"
        | "GRADE_READ"
        | "CLASS_LOGBOOK_READ"
        | "CLASS_LOGBOOK_MANAGE"
        | "RESOURCE_ASSIGNMENT_MANAGE"
        | "RESOURCE_ASSIGNMENT_READ" => {
            matches!(target, "class_group" | "class_subject" | "lesson_session")
        }
        "ATTENDANCE_RECORD" | "ASSESSMENT_MANAGE" | "GRADE_MANAGE" => matches!(
            target,
            "class_group" | "class_subject" | "lesson_session" | "assessment"
        ),
        _ => false,
    }
}
