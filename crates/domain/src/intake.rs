use super::*;
use crate::academic::short_name;
use std::collections::HashSet;
pub(crate) fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
fn text(value: String) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(Error::Invalid("A value is required"));
    }
    Ok(value.into())
}
#[derive(Clone, Copy, PartialEq)]
pub enum LabelKind {
    Discipline,
    Placement,
    Role,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Students,
    Guardians,
    Teachers,
    Staff,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub id: String,
    pub school_id: SchoolId,
    pub name: String,
    pub short_name: String,
    pub is_active: bool,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configure {
    pub id: String,
    pub name: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub short_name: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
}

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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Configuration {
    pub school_id: SchoolId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finance_currency: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub owner_subject_id: Option<Option<SubjectId>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub pending_owner_staff_id: Option<Option<ActorId>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub country: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub city: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub postal_address: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub phone: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub email: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub school_code: Option<Option<String>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub issuing_name: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enforce_schedule_conflicts: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_enforce_workload_fulfillment: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_exclude_break_slots: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_min_day_gap_same_subject: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_preferred_period_definition_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_allow_unassigned_teacher_placements: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_use_homeroom_teacher_fallback: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_generation_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_min_period_span: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timetable_max_period_span: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_branding_purposes: Option<Vec<String>>,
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
impl Configure {
    pub fn apply(self, old: Option<Label>, school: SchoolId, at: Instant) -> Result<Label> {
        let name = text(self.name)?;
        let short = self
            .short_name
            .unwrap_or_else(|| old.as_ref().map(|v| v.short_name.clone()));
        Ok(Label {
            id: text(self.id)?,
            school_id: school,
            short_name: short_name(&name, short.as_deref())?,
            name,
            is_active: self
                .is_active
                .unwrap_or_else(|| old.as_ref().is_none_or(|v| v.is_active)),
            created_at: old.map_or(at, |v| v.created_at),
            updated_at: at,
        })
    }
}
pub fn default_roles(school: &SchoolId, at: Instant) -> Vec<Label> {
    [
        ("directeur", "Directeur"),
        ("deputy_director", "Directeur adjoint"),
        ("studies_director", "Directeur des études"),
        ("educateur", "Éducateur"),
        ("cpe", "CPE"),
        ("secretary", "Secrétaire"),
        ("accountant", "Comptable"),
        ("it_admin", "Administrateur informatique"),
    ]
    .into_iter()
    .map(|(code, name)| Label {
        id: format!("sr-{school}-{code}"),
        school_id: school.clone(),
        name: name.into(),
        short_name: code.into(),
        is_active: true,
        created_at: at,
        updated_at: at,
    })
    .collect()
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
impl Configuration {
    pub fn apply(self, mut v: School, locked: bool) -> Result<School> {
        if v.id != self.school_id {
            return Err(Error::Forbidden);
        }
        if self
            .owner_subject_id
            .is_some_and(|x| x != v.owner_subject_id)
            || self
                .pending_owner_staff_id
                .is_some_and(|x| x != v.pending_owner_staff_id)
        {
            return Err(Error::Conflict(
                "SCHOOL_OWNER_COMMAND_REQUIRED",
                "Use the accepted ownership transfer workflow to change the owner".into(),
            ));
        }
        if let Some(n) = self.name {
            v.name = text(n)?
        }
        v.short_name = Some(short_name(
            &v.name,
            self.short_name.as_deref().or(v.short_name.as_deref()),
        )?);
        if let Some(tz) = self.time_zone {
            v.time_zone = text(tz)?;
            v.time_zone
                .parse::<chrono_tz::Tz>()
                .map_err(|_| Error::Invalid("Invalid IANA time zone"))?;
        }
        if let Some(cur) = self.finance_currency {
            if cur.len() != 3 || !cur.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err(Error::Invalid("Invalid currency"));
            }
            if v.finance_currency.as_ref() != Some(&cur) && locked {
                return Err(Error::Conflict(
                    "SCHOOL_CURRENCY_LOCKED",
                    "School currency cannot change after financial records exist".into(),
                ));
            }
            v.finance_currency = Some(cur)
        }
        if let Some(value) = self.country {
            v.country = value.map(text).transpose()?
        }
        if let Some(value) = self.city {
            v.city = value.map(text).transpose()?
        }
        if let Some(value) = self.postal_address {
            v.postal_address = value
                .filter(|v| !v.trim().is_empty())
                .map(text)
                .transpose()?
        }
        if let Some(value) = self.phone {
            v.phone = value
                .filter(|v| !v.trim().is_empty())
                .map(text)
                .transpose()?
        }
        if let Some(value) = self.email {
            v.email = value
                .filter(|v| !v.trim().is_empty())
                .map(text)
                .transpose()?
        }
        if let Some(value) = self.school_code {
            v.school_code = value
                .filter(|v| !v.trim().is_empty())
                .map(text)
                .transpose()?
        }
        if let Some(value) = self.issuing_name {
            v.issuing_name = value
                .filter(|v| !v.trim().is_empty())
                .map(text)
                .transpose()?
        }
        if let Some(value) = self.enforce_schedule_conflicts {
            v.enforce_schedule_conflicts = value
        }
        if let Some(value) = self.timetable_enforce_workload_fulfillment {
            v.timetable_enforce_workload_fulfillment = value
        }
        if let Some(value) = self.timetable_exclude_break_slots {
            v.timetable_exclude_break_slots = value
        }
        if let Some(value) = self.timetable_min_day_gap_same_subject {
            v.timetable_min_day_gap_same_subject = value
        }
        if let Some(value) = self.timetable_preferred_period_definition_ids {
            v.timetable_preferred_period_definition_ids = value
        }
        if let Some(value) = self.timetable_allow_unassigned_teacher_placements {
            v.timetable_allow_unassigned_teacher_placements = value
        }
        if let Some(value) = self.timetable_use_homeroom_teacher_fallback {
            v.timetable_use_homeroom_teacher_fallback = value
        }
        if let Some(value) = self.timetable_generation_mode {
            v.timetable_generation_mode = value
        }
        if let Some(value) = self.timetable_min_period_span {
            v.timetable_min_period_span = value
        }
        if let Some(value) = self.timetable_max_period_span {
            v.timetable_max_period_span = value
        }
        if let Some(value) = self.public_branding_purposes {
            v.public_branding_purposes = value
        }
        v.timetable_preferred_period_definition_ids = v
            .timetable_preferred_period_definition_ids
            .into_iter()
            .map(text)
            .collect::<Result<_>>()?;
        if !matches!(v.timetable_generation_mode.as_str(), "weekly" | "free")
            || v.timetable_min_period_span == 0
            || v.timetable_min_period_span > v.timetable_max_period_span
        {
            return Err(Error::Invalid("Invalid timetable settings"));
        }
        if v.public_branding_purposes
            .iter()
            .any(|s| !matches!(s.as_str(), "school.logo" | "school.crest"))
        {
            return Err(Error::Invalid("Invalid branding purpose"));
        }
        let mut seen = HashSet::new();
        v.public_branding_purposes
            .retain(|s| seen.insert(s.clone()));
        Ok(v)
    }
}
