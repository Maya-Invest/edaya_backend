use crate::domain::*;
use chrono::NaiveDate;
use std::fmt::Write;

/// The directory and report roster use the same deterministic French ordering.
/// Hex keeps ICU byte order on text-only ports. A separator below '0' lets the
/// original UTF-8 break ties between canonically equivalent spellings.
pub fn french_sort_key(text: &str) -> Result<String> {
    let collator =
        icu_collator::Collator::try_new(icu_locale_core::locale!("fr").into(), Default::default())
            .map_err(|_| Error::Storage)?;
    let mut bytes = Vec::<u8>::new();
    let Ok(()) = collator.write_sort_key_to(text, &mut bytes);
    let mut key = String::with_capacity(2 * bytes.len() + 1 + text.len());
    for byte in bytes {
        write!(key, "{byte:02x}").map_err(|_| Error::Storage)?;
    }
    key.push('!');
    key.push_str(text);
    Ok(key)
}

#[derive(Debug, Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Roster,
    Name,
    Class,
    Status,
    Average,
    Attendance,
}
#[derive(Debug, Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Asc,
    Desc,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Query {
    pub q: String,
    pub view: Option<String>,
    pub class_group_id: Option<ClassId>,
    pub period_id: Option<String>,
    pub status: Option<String>,
    pub photo_review: Option<String>,
    pub sort: Sort,
    pub sort_dir: Direction,
    pub offset: Option<u32>,
    pub limit: Option<u32>,
}
impl Query {
    pub fn validate(&self) -> Result<()> {
        if self.q.encode_utf16().count() > 240
            || self
                .view
                .as_ref()
                .is_some_and(|s| s != "class-roster" || self.class_group_id.is_none())
            || self.period_id.as_ref().is_some_and(|s| s.trim().is_empty())
            || self
                .status
                .as_deref()
                .is_some_and(|s| !matches!(s, "active" | "inactive" | "graduated" | "archived"))
            || self.photo_review.as_ref().is_some_and(|s| s != "pending")
            || self.limit.is_some_and(|n| !(1..=100).contains(&n))
        {
            return Err(Error::Invalid("Invalid student directory query"));
        }
        Ok(())
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: StudentId,
    pub first_name: String,
    pub last_name: String,
    pub identifier: Option<String>,
    pub source_full_name: Option<String>,
    pub global_identifier: Option<String>,
    pub place_of_birth: Option<String>,
    pub nationality: Option<String>,
    pub birthdate: Option<NaiveDate>,
    pub enrollment_date: Option<NaiveDate>,
    pub gender: Option<String>,
    pub subject_id: Option<SubjectId>,
    pub status: String,
    pub class_id: Option<ClassId>,
    pub enrollment_id: Option<EnrollmentId>,
    pub guardian_name: Option<String>,
    pub photo_attachment_id: Option<String>,
    pub photo_url: Option<String>,
    pub pending_photo: bool,
    pub average: Option<f64>,
    pub attendance: Option<f64>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Page {
    pub rows: Vec<Row>,
    pub total: u64,
    pub offset: u32,
    pub limit: u32,
}
#[derive(Debug, Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum GuardianSort {
    #[default]
    Roster,
    Name,
    Phone,
    Relation,
    Students,
}
#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Guardians {
    pub q: String,
    pub sort: GuardianSort,
    pub sort_dir: Direction,
    pub offset: Option<u32>,
    pub limit: Option<u32>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudentDetails {
    pub student_id: StudentId,
    pub class_scope: Option<ClassScope>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassScope {
    pub class_group_id: ClassId,
    pub period_id: String,
}
