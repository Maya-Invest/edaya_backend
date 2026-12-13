use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionLine {
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub starts_at: Instant,
    pub class_label: String,
    pub display_label: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LedgerFacts {
    pub currency: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<i64>,
    pub lines: Vec<LedgerLine>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LedgerLine {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_day: Option<String>,
    pub amount: i64,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IncidentFacts {
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
    pub paragraphs: Vec<String>,
    pub reporters: Vec<Signer>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Facts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logbook: Option<Box<LogbookFacts>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript: Option<Vec<TranscriptLine>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incident: Option<IncidentFacts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finance: Option<LedgerFacts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<Box<ReportFacts>>,
    pub time_zone: String,
    pub school_name: String,
    pub school_year: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matricule: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub birth_date: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub ended_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staff_fields: Option<Fields>,
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub sessions: Vec<SessionLine>,
}
impl Facts {
    pub fn from_school(s: &School, y: &AcademicYear, official: bool) -> Self {
        Self {
            report: None,
            finance: None,
            incident: None,
            logbook: None,
            transcript: None,
            time_zone: s.time_zone.clone(),
            school_name: if official {
                s.issuing_name.as_ref().unwrap_or(&s.name)
            } else {
                &s.name
            }
            .clone(),
            school_year: y.name.clone(),
            school_city: s.city.clone(),
            school_address: s.postal_address.clone(),
            school_phone: s.phone.clone(),
            school_code: s.school_code.clone(),
            student_name: None,
            matricule: None,
            birth_date: None,
            class_label: None,
            teacher_name: None,
            date: None,
            status: None,
            end_reason: None,
            ended_at: None,
            staff_fields: None,
            names: vec![],
            sessions: vec![],
        }
    }
    pub fn time(&self, now: Instant) -> Result<String> {
        let zone = self
            .time_zone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| Error::Storage)?;
        Ok(now.with_timezone(&zone).format("%H:%M").to_string())
    }
    pub fn day(&self, now: Instant) -> Result<String> {
        let zone = self
            .time_zone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| Error::Storage)?;
        Ok(now.with_timezone(&zone).date_naive().to_string())
    }
}
