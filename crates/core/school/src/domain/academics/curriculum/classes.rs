use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub school_id: SchoolId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CategoryInput {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_id: Option<SchoolId>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LevelInput {
    pub id: GradeId,
    pub school_id: SchoolId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub order: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateClass {
    pub id: ClassId,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub grade_level_id: GradeId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capacity: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attendance_mode: Option<AttendanceMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homeroom_staff_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditClass {
    pub class_group_id: ClassId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub capacity: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attendance_mode: Option<AttendanceMode>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub homeroom_staff_id: Option<Option<ActorId>>,
}
impl CategoryInput {
    pub fn prepare(
        self,
        school: SchoolId,
        old: Option<Category>,
        now: Instant,
    ) -> Result<Category> {
        if self.school_id.as_ref().is_some_and(|s| s != &school) {
            return Err(Error::Forbidden);
        }
        let n = text(&self.name)?;
        Ok(Category {
            id: text(&self.id)?,
            school_id: school,
            short_name: name(
                &n,
                self.short_name.as_deref(),
                old.as_ref().and_then(|v| v.short_name.as_deref()),
            )?,
            name: n,
            created_at: self
                .created_at
                .or_else(|| old.map(|v| v.created_at))
                .unwrap_or(now),
        })
    }
}
impl LevelInput {
    pub fn prepare(self, old: Option<Grade>, now: Instant) -> Result<Grade> {
        if self.order == 0 || self.order > i32::MAX as u32 {
            return Err(Error::Invalid("Invalid grade order"));
        }
        let n = text(&self.name)?;
        let short_name = name(
            &n,
            self.short_name.as_deref(),
            old.as_ref().and_then(|v| v.short_name.as_deref()),
        )?;
        let mut v = Grade {
            id: self.id,
            school_id: self.school_id,
            name: n,
            short_name,
            order: self.order,
            cycle: self.cycle.as_deref().map(text).transpose()?,
            created_at: self.created_at.unwrap_or(now),
            report_settings: vec![],
            grading_policies: vec![],
        };
        if let Some(old) = old {
            if old.school_id != v.school_id {
                return Err(Error::Forbidden);
            }
            v.created_at = self.created_at.unwrap_or(old.created_at);
            v.grading_policies = old.grading_policies;
            v.report_settings = old.report_settings;
        }
        Ok(v)
    }
}
impl CreateClass {
    pub fn prepare(self, old: Option<&Class>, grade: &Grade, at: Instant) -> Result<Class> {
        let n = text(&self.name)?;
        if self.capacity == Some(0) {
            return Err(Error::Invalid("Invalid capacity"));
        }
        Ok(Class {
            id: self.id,
            academic_year_id: self.academic_year_id,
            grade_level_id: self.grade_level_id,
            grade_order: i32::try_from(grade.order)
                .map_err(|_| Error::Invalid("Invalid grade order"))?,
            school_id: self.school_id,
            short_name: name(
                &n,
                self.short_name.as_deref(),
                old.and_then(|v| v.short_name.as_deref()),
            )?,
            name: n,
            homeroom_staff_id: self.homeroom_staff_id,
            capacity: self.capacity,
            attendance_mode: self.attendance_mode.unwrap_or(AttendanceMode::Session),
            created_at: Some(
                self.created_at
                    .or_else(|| old.and_then(|v| v.created_at))
                    .unwrap_or(at),
            ),
        })
    }
}
impl EditClass {
    pub fn apply(self, mut v: Class) -> Result<Class> {
        if let Some(n) = self.name {
            v.name = text(&n)?
        }
        // ClassGroup.copyWith carries a short name only when the caller supplies one.
        v.short_name = self
            .short_name
            .as_deref()
            .map(|s| short_name(&v.name, Some(s)))
            .transpose()?;
        if let Some(b) = self.capacity {
            if b == Some(0) {
                return Err(Error::Invalid("Invalid capacity"));
            }
            v.capacity = b
        }
        if let Some(m) = self.attendance_mode {
            v.attendance_mode = m
        }
        if let Some(id) = self.homeroom_staff_id {
            v.homeroom_staff_id = id
        }
        Ok(v)
    }
}
