use super::*;

fn school() -> String {
    "school".into()
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEntry {
    pub id: String,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub start_date: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub end_date: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub is_non_school_day: bool,
    #[serde(default = "school")]
    pub scope_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope_id: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
impl CalendarEntry {
    pub fn validate(&mut self) -> Result<()> {
        self.id = required(&self.id)?;
        self.title = required(&self.title)?;
        for v in [
            &mut self.scope_id,
            &mut self.location,
            &mut self.description,
            &mut self.start_time,
            &mut self.end_time,
        ] {
            clean(v)?
        }
        if !matches!(self.kind.as_str(), "holiday" | "break" | "event" | "other")
            || !matches!(
                self.scope_kind.as_str(),
                "school" | "grade_level" | "class_group"
            )
            || (self.scope_kind == "school") != self.scope_id.is_none()
            || self
                .location
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 200)
        {
            return Err(Error::Invalid("Invalid calendar event"));
        }
        let valid = |v: &String| {
            v.len() == 5
                && v.as_bytes()[2] == b':'
                && chrono::NaiveTime::parse_from_str(v, "%H:%M").is_ok()
        };
        if self.start_date > self.end_date
            || !self.start_time.as_ref().is_none_or(valid)
            || !self.end_time.as_ref().is_none_or(valid)
            || self.end_time.is_some()
                && (self.start_time.is_none()
                    || self.start_date.date_naive() == self.end_date.date_naive()
                        && self.end_time <= self.start_time)
        {
            return Err(Error::Invalid("Invalid event time or date range"));
        }
        Ok(())
    }
    pub fn applies(&self, class: &Class) -> bool {
        self.school_id == class.school_id
            && self.academic_year_id == class.academic_year_id
            && match self.scope_kind.as_str() {
                "school" => true,
                "class_group" => self.scope_id.as_deref() == Some(class.id.as_str()),
                "grade_level" => self.scope_id.as_deref() == Some(class.grade_level_id.as_str()),
                _ => false,
            }
    }
}
