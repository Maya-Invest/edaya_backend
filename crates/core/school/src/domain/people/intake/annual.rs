use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StudentAnnual {
    pub id: String,
    pub school_id: SchoolId,
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement_status_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_repeating: Option<bool>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditStudentAnnual {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub placement_status_id: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub is_repeating: Option<Option<bool>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TeacherAnnual {
    pub id: String,
    pub school_id: SchoolId,
    pub teacher_id: ActorId,
    pub academic_year_id: YearId,
    pub discipline_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declared_hours: Option<f64>,
    pub hours_period: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours_period_label: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditTeacherAnnual {
    pub teacher_id: ActorId,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discipline_ids: Option<Vec<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub declared_hours: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours_period: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub hours_period_label: Option<Option<String>>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Corrected {
    pub id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub identifier: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Correct {
    pub group: Group,
    pub entity_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub expected_identifier: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub identifier: Option<String>,
    pub request_id: String,
}
impl Correct {
    pub fn review(&self, record: Option<(Option<String>, bool)>) -> Result<Corrected> {
        let Some((_, service)) = record.filter(|(id, _)| *id == self.expected_identifier) else {
            return Err(Error::Conflict(
                "IDENTIFIER_REVIEW_STALE",
                "The current identifier changed".into(),
            ));
        };
        if service {
            return Err(Error::Conflict(
                "SERVICE_ACCOUNT_IDENTIFIER_FORBIDDEN",
                "Service accounts use name and short name".into(),
            ));
        }
        Ok(Corrected {
            id: self.entity_id.clone(),
            identifier: people::identifier(self.identifier.clone())?,
        })
    }
}
impl EditStudentAnnual {
    pub fn apply(
        self,
        old: Option<StudentAnnual>,
        school: SchoolId,
        generate: impl FnOnce() -> String,
        at: Instant,
    ) -> Result<StudentAnnual> {
        let mut v = old.unwrap_or_else(|| StudentAnnual {
            id: generate(),
            school_id: school,
            student_id: self.student_id,
            academic_year_id: self.academic_year_id,
            placement_status_id: None,
            is_repeating: None,
            created_at: at,
            updated_at: at,
        });
        if let Some(id) = self.placement_status_id {
            v.placement_status_id = id.map(text).transpose()?
        }
        if let Some(b) = self.is_repeating {
            v.is_repeating = b
        }
        v.updated_at = at;
        Ok(v)
    }
}
impl EditTeacherAnnual {
    pub fn apply(
        self,
        old: Option<TeacherAnnual>,
        school: SchoolId,
        generate: impl FnOnce() -> String,
        at: Instant,
    ) -> Result<TeacherAnnual> {
        let mut v = old.unwrap_or_else(|| TeacherAnnual {
            id: generate(),
            school_id: school,
            teacher_id: self.teacher_id,
            academic_year_id: self.academic_year_id,
            discipline_ids: vec![],
            declared_hours: None,
            hours_period: "unspecified".into(),
            hours_period_label: None,
            created_at: at,
            updated_at: at,
        });
        if let Some(ids) = self.discipline_ids {
            v.discipline_ids = ids.into_iter().map(text).collect::<Result<_>>()?
        }
        if let Some(h) = self.declared_hours {
            v.declared_hours = h
        }
        if let Some(p) = self.hours_period {
            v.hours_period = p
        }
        if let Some(l) = self.hours_period_label {
            v.hours_period_label = l.map(text).transpose()?
        }
        if v.discipline_ids.iter().collect::<HashSet<_>>().len() != v.discipline_ids.len()
            || v.declared_hours.is_some_and(|h| !h.is_finite() || h < 0.)
            || !matches!(
                v.hours_period.as_str(),
                "unspecified" | "week" | "month" | "term" | "academic_year" | "other"
            )
            || (v.hours_period == "other") != v.hours_period_label.is_some()
        {
            return Err(Error::Invalid("Invalid disciplines, hours or period label"));
        }
        v.updated_at = at;
        Ok(v)
    }
}
