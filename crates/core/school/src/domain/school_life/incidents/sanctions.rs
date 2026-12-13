use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Configure {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(default)]
    pub kind: ActionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_duration_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DisciplinaryAction {
    pub id: String,
    pub name: String,
    pub short_name: String,
    #[serde(default)]
    pub kind: ActionKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_duration_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    pub school_id: SchoolId,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Assign {
    pub id: String,
    pub student_id: StudentId,
    pub disciplinary_action_id: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    pub school_id: SchoolId,
    pub incident_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sanction {
    pub id: String,
    pub student_id: StudentId,
    pub disciplinary_action_id: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub created_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub id: String,
    pub student_id: StudentId,
    pub disciplinary_action_id: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
    pub school_id: SchoolId,
    pub incident_id: String,
    pub assigned_by_staff_id: ActorId,
    pub status: ActionStatus,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SetStatus {
    pub student_disciplinary_action_id: String,
    pub status: ActionStatus,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Resolve {
    pub incident_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Decisions {
    pub incident_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_notes: Option<String>,
    pub involved_students: Vec<Participant>,
    #[serde(default)]
    pub sanctions: Vec<Sanction>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Outcomes {
    pub incident: Incident,
    pub involvements: Vec<Involvement>,
    pub sanctions: Vec<Applied>,
}
impl Configure {
    pub fn configure(self, school_id: SchoolId, now: Instant) -> Result<DisciplinaryAction> {
        if self.severity.is_some_and(|v| v <= 0. || !v.is_finite())
            || self.default_duration_days == Some(0)
        {
            return Err(Error::Invalid("Severity and duration must be positive"));
        }
        Ok(DisciplinaryAction {
            id: required(&self.id)?,
            school_id,
            name: required(&self.name)?,
            short_name: academic::short_name(&self.name, self.short_name.as_deref())?,
            kind: self.kind,
            severity: self.severity,
            default_duration_days: self.default_duration_days,
            description: note(self.description)?,
            created_at: self.created_at.unwrap_or(now),
        })
    }
}
impl Decisions {
    pub fn validate(&self) -> Result<()> {
        if self.involved_students.is_empty() {
            return Err(Error::Invalid("Student required"));
        }
        let mut students = std::collections::HashSet::new();
        for link in &self.involved_students {
            if !students.insert(&link.student_id) {
                return Err(Error::Conflict(
                    "DUPLICATE_STUDENT_IN_RESOLVE",
                    format!(
                        "Student {} appears more than once in involvedStudents",
                        link.student_id
                    ),
                ));
            }
        }
        for sanction in &self.sanctions {
            if !students.contains(&sanction.student_id) {
                return Err(Error::Conflict(
                    "SANCTION_STUDENT_NOT_INVOLVED",
                    format!(
                        "Student {} must be listed in involvedStudents before applying a sanction",
                        sanction.student_id
                    ),
                ));
            }
        }
        Ok(())
    }
}
impl Applied {
    pub fn transition(&mut self, status: ActionStatus, now: Instant) -> Result<()> {
        if self.status != ActionStatus::Active && self.status != status {
            return Err(Error::Conflict(
                "DISCIPLINARY_ACTION_STATUS_FINAL",
                format!("Disciplinary action {} status is final", self.id),
            ));
        }
        self.status = status;
        self.updated_at = now;
        Ok(())
    }
}
