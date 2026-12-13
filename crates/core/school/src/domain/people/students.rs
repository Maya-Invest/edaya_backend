use crate::domain::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttendanceMode {
    Daily,
    Session,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Class {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    pub id: ClassId,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub grade_level_id: GradeId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homeroom_staff_id: Option<ActorId>,
    pub grade_order: i32,
    pub capacity: Option<u32>,
    pub attendance_mode: AttendanceMode,
}
impl Class {
    pub fn check_capacity(&self, occupied: u32) -> Result<()> {
        if self.capacity.is_some_and(|cap| occupied >= cap) {
            Err(Error::Conflict(
                "CLASS_GROUP_CAPACITY_EXCEEDED",
                format!(
                    "Class group {} has reached its enrollment capacity",
                    self.id
                ),
            ))
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Student {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_full_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global_identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_of_birth: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nationality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::domain::people::optional_instant")]
    pub birth_date: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::domain::people::optional_instant")]
    pub enrollment_date: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<SubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::domain::people::optional_instant")]
    pub created_at: Option<Instant>,
    pub id: StudentId,
    pub school_id: SchoolId,
    pub first_name: String,
    pub last_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    pub status: String,
}
impl Student {
    pub fn check_active(&self) -> Result<()> {
        if self.status != "active" {
            return Err(Error::Conflict(
                "STUDENT_NOT_ACTIVE",
                format!("Student {} is not active and cannot be enrolled", self.id),
            ));
        }
        Ok(())
    }
}
