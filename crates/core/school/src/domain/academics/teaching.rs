use crate::domain::people::family::enabled;
use crate::domain::*;
use crate::domain::{people::family, read_models::directory};

/// References resolved for one subject assignment in its school transaction.
#[derive(Debug, Deserialize)]
pub struct AssignedSubject {
    pub offering: OfferingId,
    pub class: ClassId,
    pub year: YearId,
    pub grade: GradeId,
    pub subject: AcademicSubjectId,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Teacher {
    pub id: ActorId,
    pub school_id: SchoolId,
    pub first_name: String,
    pub last_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<SubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_full_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_attachment_id: Option<String>,
    #[serde(default = "enabled")]
    pub is_active: bool,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum AssignmentStatus {
    Active,
    Ended,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Teaching {
    Homeroom { class_group_id: ClassId },
    Subject { class_subject_id: OfferingId },
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub id: String,
    pub teacher_id: ActorId,
    pub academic_year_id: YearId,
    pub status: AssignmentStatus,
    #[serde(flatten)]
    pub teaching: Teaching,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responsibility: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
impl Assignment {
    pub fn effective(&self, now: Instant) -> bool {
        self.status == AssignmentStatus::Active
            && self.starts_at.is_none_or(|v| v <= now)
            && self.ends_at.is_none_or(|v| now < v)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subject {
    pub id: AcademicSubjectId,
    pub school_id: SchoolId,
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
    pub name: String,
    pub category_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discipline_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_module_id: Option<String>,
    #[serde(default)]
    pub report_order: u32,
    #[serde(default)]
    pub is_optional: bool,
    #[serde(default = "mint")]
    pub color: String,
    #[serde(flatten)]
    pub workload: Workload,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
fn mint() -> String {
    "mint".into()
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coefficient: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub periods_per_week: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_period_span: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_period_span: Option<u32>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassSubject {
    pub id: OfferingId,
    pub subject_id: AcademicSubjectId,
    pub class_group_id: ClassId,
    #[serde(default = "enabled")]
    pub is_offered: bool,
    #[serde(default)]
    pub participation_revision: u32,
    #[serde(default)]
    pub completed_percentage: f64,
    #[serde(default)]
    pub chapter_count: u32,
    #[serde(default)]
    pub ongoing_chapter_count: u32,
    #[serde(default)]
    pub completed_chapter_count: u32,
    #[serde(flatten)]
    pub workload: Workload,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Program {
    pub subjects: Vec<Subject>,
    pub offerings: Vec<ClassSubject>,
}
use family::Change;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegisterTeacher {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub send_account_invitation: Option<bool>,
    pub school_id: SchoolId,
    pub request_id: String,
    pub id: Option<ActorId>,
    first_name: String,
    last_name: String,
    identifier: Option<String>,
    source_full_name: Option<String>,
    subject_id: Option<SubjectId>,
    signature_attachment_id: Option<String>,
    photo_url: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    notification_email: Option<String>,
    notification_phone: Option<String>,
    #[serde(default = "enabled")]
    is_active: bool,
    created_at: Option<Instant>,
}
impl RegisterTeacher {
    pub fn create(self, id: ActorId, now: Instant) -> Result<Teacher> {
        if self.subject_id.is_some() {
            return Err(Error::Forbidden);
        }
        if self.signature_attachment_id.is_some() {
            return Err(Error::Conflict(
                "TEACHER_SIGNATURE_COMMAND_REQUIRED",
                "Signatures require the teacher signature commands".into(),
            ));
        }
        if self.photo_url.is_some() {
            return Err(invalid_photo());
        }
        Teacher {
            id,
            school_id: self.school_id,
            first_name: self.first_name,
            last_name: self.last_name,
            subject_id: None,
            signature_attachment_id: None,
            photo_url: None,
            identifier: people::identifier(self.identifier)?,
            source_full_name: self.source_full_name,
            email: self.email,
            phone: self.phone,
            notification_email: self.notification_email,
            notification_phone: self.notification_phone,
            is_active: self.is_active,
            created_at: self.created_at.unwrap_or(now),
        }
        .validated()
    }
}
pub(in crate::domain) fn invalid_photo() -> Error {
    Error::Conflict(
        "PROFILE_PHOTO_URL_INVALID",
        "Portrait URL must reference this owner’s completed portrait".into(),
    )
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TeacherEdit {
    pub teacher_id: ActorId,
    #[serde(default)]
    first_name: Change<String>,
    #[serde(default)]
    last_name: Change<String>,
    #[serde(default)]
    identifier: Change<Option<String>>,
    #[serde(default)]
    source_full_name: Change<Option<String>>,
    #[serde(default)]
    email: Change<Option<String>>,
    #[serde(default)]
    phone: Change<Option<String>>,
    #[serde(default)]
    photo_url: Change<Option<String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnTeacherEdit {
    first_name: String,
    last_name: String,
    #[serde(default)]
    email: Change<Option<String>>,
    #[serde(default)]
    phone: Change<Option<String>>,
}
impl Teacher {
    fn validated(mut self) -> Result<Self> {
        self.first_name = self.first_name.trim().into();
        self.last_name = self.last_name.trim().into();
        if self.first_name.is_empty()
            || self.last_name.is_empty()
            || self
                .source_full_name
                .as_deref()
                .is_some_and(|s| s.trim().is_empty())
        {
            return Err(Error::Invalid("Invalid teacher name"));
        }
        for field in [
            &mut self.email,
            &mut self.phone,
            &mut self.notification_email,
            &mut self.notification_phone,
        ]
        .into_iter()
        .flatten()
        {
            *field = field.trim().into();
            if field.is_empty() {
                return Err(Error::Invalid("Invalid teacher contact"));
            }
        }
        Ok(self)
    }
    pub fn edit(mut self, q: TeacherEdit) -> Result<Self> {
        if self.id != q.teacher_id {
            return Err(Error::Forbidden);
        }
        q.first_name.apply(&mut self.first_name);
        q.last_name.apply(&mut self.last_name);
        q.source_full_name.apply(&mut self.source_full_name);
        q.email.apply(&mut self.email);
        q.phone.apply(&mut self.phone);
        if let Change::Set(value) = q.identifier {
            people::preserve_identifier(&self.identifier, value)?
        }
        q.photo_url.apply(&mut self.photo_url);
        self.validated()
    }
    pub fn edit_own(mut self, q: OwnTeacherEdit) -> Result<Self> {
        self.first_name = q.first_name;
        self.last_name = q.last_name;
        q.email.apply(&mut self.email);
        q.phone.apply(&mut self.phone);
        self.email = self.email.filter(|s| !s.trim().is_empty());
        self.phone = self.phone.filter(|s| !s.trim().is_empty());
        self.validated()
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssignTeacher {
    pub id: String,
    teacher_id: ActorId,
    academic_year_id: YearId,
    kind: String,
    pub class_group_id: Option<ClassId>,
    class_subject_id: Option<OfferingId>,
    responsibility: Option<String>,
    status: Option<AssignmentStatus>,
    starts_at: Option<Instant>,
    ends_at: Option<Instant>,
}
impl AssignTeacher {
    pub fn resolve(self, old: Option<Assignment>, now: Instant) -> Result<Assignment> {
        let teaching = match (
            self.kind.as_str(),
            self.class_group_id,
            self.class_subject_id,
        ) {
            ("homeroom", Some(class_group_id), None) => Teaching::Homeroom { class_group_id },
            ("subject", _, Some(class_subject_id)) => Teaching::Subject { class_subject_id },
            _ => return Err(Error::Invalid("Invalid assignment target")),
        };
        let status = self.status.unwrap_or(AssignmentStatus::Active);
        let responsibility = self.responsibility.map(|s| s.trim().to_string());
        if self.id.trim().is_empty()
            || responsibility.as_deref() == Some("")
            || status == AssignmentStatus::Ended && self.ends_at.is_none()
        {
            return Err(Error::Invalid("Invalid teacher assignment"));
        }
        Ok(Assignment {
            id: self.id.trim().into(),
            teacher_id: self.teacher_id,
            academic_year_id: self.academic_year_id,
            teaching,
            status,
            responsibility,
            starts_at: self.starts_at,
            ends_at: self.ends_at,
            updated_at: old.as_ref().map(|_| now),
            created_at: old.map_or(now, |a| a.created_at),
        })
    }
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TeacherSort {
    #[default]
    Roster,
    Name,
    Assignments,
    Status,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Activity {
    #[default]
    All,
    Active,
    Inactive,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeacherQuery {
    pub q: String,
    pub sort: TeacherSort,
    pub sort_dir: directory::Direction,
    pub status: Activity,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}
