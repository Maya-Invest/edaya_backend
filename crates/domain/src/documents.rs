use super::*;
use crate::files::Attachment;
use std::collections::BTreeMap;
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Titles {
    pub fr: String,
    pub en: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub template_key: String,
    pub template_version: String,
    pub locales: Vec<String>,
    pub format: String,
    pub source_type: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub numbering_kind: Option<String>,
    pub teacher_operational: bool,
    pub family_download: bool,
    pub titles: Titles,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Fields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipient: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub request_id: String,
    pub template_key: String,
    pub source_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_period_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_id: Option<ActorId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staff_fields: Option<Fields>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuance_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manage {
    pub request_id: String,
    pub issuance_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Projection {
    pub id: String,
    pub template_key: String,
    pub template_version: String,
    pub title: String,
    pub locale: String,
    pub academic_year_id: YearId,
    pub source_type: String,
    pub source_id: String,
    pub source_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifact_attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaces_issuance_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_by_issuance_id: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub voided_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub void_reason: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    pub family_download: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionLine {
    #[serde(serialize_with = "crate::serialize_instant")]
    pub starts_at: Instant,
    pub class_label: String,
    pub display_label: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LedgerFacts {
    pub currency: String,
    #[serde(serialize_with = "crate::serialize_instant")]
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
    #[serde(serialize_with = "crate::serialize_instant")]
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
        serialize_with = "crate::people::optional_instant"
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
        serialize_with = "crate::people::optional_instant"
    )]
    pub ended_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staff_fields: Option<Fields>,
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub sessions: Vec<SessionLine>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Packet {
    pub projection: Projection,
    pub facts: Facts,
    pub assets: Assets,
    pub input: Issue,
    pub issuer: ActorId,
    pub attempt: u32,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub lease: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub packet: Packet,
    pub file: Attachment,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

pub type Assets = BTreeMap<String, Attachment>;
pub fn iso(v: Instant) -> String {
    v.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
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
impl Query {
    pub fn includes(&self, r: &Projection) -> bool {
        self.student_id
            .as_ref()
            .is_none_or(|id| Some(id) == r.student_id.as_ref())
            && self
                .academic_year_id
                .as_ref()
                .is_none_or(|id| id == &r.academic_year_id)
            && self
                .class_group_id
                .as_ref()
                .is_none_or(|id| Some(id) == r.class_group_id.as_ref())
            && self
                .template_key
                .as_ref()
                .is_none_or(|id| id == &r.template_key)
            && self.source_id.as_ref().is_none_or(|id| id == &r.source_id)
            && self.status.as_ref().is_none_or(|id| id == &r.status)
    }
}
impl Template {
    pub fn visible(&self, kind: Kind) -> bool {
        match kind {
            Kind::Teacher => self.teacher_operational,
            Kind::Guardian | Kind::Student => self.family_download,
            Kind::Staff => true,
        }
    }
    pub fn title(&self, locale: &str) -> Result<String> {
        match locale {
            "fr" => Ok(self.titles.fr.clone()),
            "en" => Ok(self.titles.en.clone()),
            _ => Err(Error::Invalid("Unknown document language")),
        }
    }
}
impl Projection {
    pub fn file_name(&self) -> String {
        let mut title = String::new();
        for c in self.title.chars() {
            if c.is_alphanumeric() {
                title.push(c)
            } else if !title.ends_with('-') {
                title.push('-')
            }
        }
        if let Some(n) = &self.number {
            title.push('-');
            title.push_str(n)
        }
        title + ".pdf"
    }
    pub fn transition(&mut self, status: &str) {
        self.status = status.into();
        self.family_download = status == "ready";
        self.failure_code = None;
    }
    pub fn paper(&self) -> bool {
        self.status == "ready"
            && matches!(
                self.template_key.as_str(),
                "schooling-certificate.v1"
                    | "enrollment-record.v1"
                    | "student-id-card.v1"
                    | "withdrawal-certificate.v1"
                    | "convocation.v1"
            )
    }
}
pub fn number(kind: &str, year: &str, n: u64) -> String {
    let prefix: String = kind
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let year = year.replace(char::is_whitespace, "");
    format!("{prefix}-{year}-{n:06}")
}
impl Packet {
    pub fn artifact(&self, school: SchoolId, id: String, now: Instant) -> Attachment {
        let owner_id = self.projection.id.clone();
        let file_name = self.projection.file_name();
        let folder = if self.projection.template_key == "incident-report.v1" {
            "incident-report"
        } else {
            "document"
        };
        let storage_key = format!(
            "{}/generated/{folder}/document_issuance/{}/{}/{}",
            files::component(school.as_str()),
            files::component(&owner_id),
            id,
            file_name.replace(['/', '\\'], "")
        );
        Attachment {
            id,
            school_id: school,
            owner_kind: "document_issuance".into(),
            owner_id,
            purpose: "document.issuance".into(),
            file_name,
            storage_key,
            mime_type: "application/pdf".into(),
            size_bytes: 0,
            status: "ready".into(),
            uploaded_by_id: self.issuer.clone(),
            checksum: None,
            created_at: now,
        }
    }
}
use crate::results::Report;
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Signer {
    pub teacher_id: ActorId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_attachment_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReportFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annual: Option<Annual>,
    pub result: Report,
    pub period_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_of_birth: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nationality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    pub teachers: BTreeMap<String, Vec<Signer>>,
    pub homeroom: Vec<Signer>,
    pub peers: Vec<f64>,
}

impl Report {
    pub fn apply_feedback(&mut self, update: &Report) {
        if self.grading.is_none()
            && self.grading_policy_revision.is_none()
            && self.revised_draft.is_none()
            && self.aggregation.is_none()
        {
            *self = update.clone();
            return;
        }
        self.teacher_comment.clone_from(&update.teacher_comment);
        self.principal_comment.clone_from(&update.principal_comment);
        let sections = results::Section::flat(&update.section_results);
        results::Section::visit(&mut self.section_results, &mut |s| {
            if let Some(previous) = sections.iter().find(|row| row.section_id == s.section_id) {
                s.comment.clone_from(&previous.comment);
            }
        })
    }
    pub fn peers(&self, peers: &[Self]) -> Vec<f64> {
        let mut values = Vec::new();
        for peer in peers.iter().filter(|p| {
            p.published()
                && p.report_configuration_revision == self.report_configuration_revision
                && p.grading_policy_revision == self.grading_policy_revision
        }) {
            let Some(item) = std::iter::once(peer)
                .chain(&peer.publication_history)
                .find(|p| {
                    p.published()
                        && !p.calculation_stale
                        && p.report_configuration_revision == self.report_configuration_revision
                        && p.grading_policy_revision == self.grading_policy_revision
                        && p.grading.as_ref().map(|g| (&g.scale_id, g.maximum))
                            == self.grading.as_ref().map(|g| (&g.scale_id, g.maximum))
                })
            else {
                return Vec::new();
            };
            if let Some(value) = item
                .grading
                .as_ref()
                .map(|g| g.value)
                .or(item.overall_average)
            {
                values.push(value)
            }
        }
        values
    }
}
use crate::assessments::Calculation;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptLine {
    pub period: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grading: Option<Calculation>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LogbookFacts {
    pub offerings: Vec<OfferingId>,
    pub payload: BookPayload,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookPayload {
    pub school_name: String,
    pub class_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_city: Option<String>,
    pub school_year: String,
    pub document_title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_to: Option<String>,
    pub subjects: Vec<BookSubject>,
    pub summary: BookCounts,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookCounts {
    pub session_count: usize,
    pub subject_count: usize,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookSubject {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_name: Option<String>,
    pub entries: Vec<BookEntry>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookEntry {
    pub date: String,
    pub time_label: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homework: Option<String>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapters: Option<Vec<BookChapter>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BookChapter {
    pub name: String,
    pub coverage_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub subjects: Vec<Label>,
    pub grades: Vec<Label>,
    pub matters: Vec<Label>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub fr: String,
    pub en: String,
}

impl Label {
    fn text(&self, en: bool) -> &str {
        if en { &self.en } else { &self.fr }
    }
    fn matches(&self, v: &str) -> bool {
        self.fr == v || self.en == v
    }
}
impl Catalog {
    pub fn subject(&self, name: &str, code: Option<&str>, en: bool) -> String {
        let v = name.trim();
        let label = code
            .and_then(|c| self.subjects.iter().find(|s| s.code.as_deref() == Some(c)))
            .or_else(|| self.subjects.iter().rev().find(|s| s.fr == v))
            .or_else(|| self.subjects.iter().rev().find(|s| s.en == v));
        label
            .filter(|l| l.matches(v))
            .map_or(name, |l| l.text(en))
            .into()
    }
    pub fn class(&self, name: &str, en: bool) -> String {
        for l in &self.grades {
            for prefix in [&l.fr, &l.en] {
                if let Some(rest) = name.trim().strip_prefix(prefix)
                    && (rest.is_empty() || rest.starts_with(' '))
                {
                    return format!("{}{rest}", l.text(en));
                }
            }
        }
        name.into()
    }
    pub fn chapter(&self, name: &str, en: bool) -> String {
        self.matters
            .iter()
            .rev()
            .find(|l| l.matches(name.trim()))
            .map_or(name, |l| l.text(en))
            .into()
    }
    pub fn period(name: &str, en: bool) -> String {
        let mut words = name.split_whitespace();
        if let (Some(label), Some(n), None) = (words.next(), words.next(), words.next())
            && n.bytes().all(|c| c.is_ascii_digit())
        {
            for (fr, english) in [("Trimestre", "Term"), ("Semestre", "Semester")] {
                if label.eq_ignore_ascii_case(fr) || label.eq_ignore_ascii_case(english) {
                    return format!("{} {n}", if en { english } else { fr });
                }
            }
        }
        name.into()
    }
}
pub fn family_note(raw: Option<&str>) -> Option<String> {
    let v = raw?.trim();
    if !v.starts_with("{\"edayaLogbook\":") {
        return (!v.is_empty()).then(|| v.to_owned());
    }
    let data: serde_json::Value = serde_json::from_str(v).ok()?;
    let fields = &data["edayaLogbook"];
    let lines = std::iter::once(&fields["content"])
        .chain(fields["objectives"].as_array().into_iter().flatten())
        .chain(std::iter::once(&fields["homework"]))
        .filter_map(|v| v.as_str())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    (!lines.is_empty()).then(|| lines.join("\n"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn book_excludes_unrecognized_and_private_notes() {
        assert_eq!(family_note(Some(r#"{"edayaLogbook":{"content":" Hello ","objectives":[" 1 ",null],"homework":" done","private":"secret"}}"#)).as_deref(),Some("Hello\n1\ndone"));
        assert_eq!(
            family_note(Some(r#"{"edayaLogbook":{"private":"secret"}}"#)),
            None
        );
        assert_eq!(family_note(Some(r#"{"edayaLogbook":bad}"#)), None);
    }
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Annual {
    pub periods: Vec<Contributor>,
    pub subjects: BTreeMap<String, AcademicSubjectId>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Contributor {
    pub period: SourcePeriod,
    pub result: Report,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourcePeriod {
    pub id: String,
    pub name: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub start_date: Instant,
}
