use super::*;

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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub voided_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub void_reason: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    pub family_download: bool,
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
        serialize_with = "crate::domain::people::optional_instant"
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

pub fn iso(v: Instant) -> String {
    v.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
