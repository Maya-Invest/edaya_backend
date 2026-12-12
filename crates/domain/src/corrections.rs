use super::*;
use attendance::{Mark, Record};

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttendanceProposal {
    pub workflow: String,
    pub target_id: String,
    pub status: Mark,
    #[serde(deserialize_with = "Option::deserialize")]
    pub notes: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub teacher_explanation: Option<String>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum Proposal {
    Report(ReportProposal),
    Logbook(logbook::Proposal),
    Incident(incidents::Proposal),
    Attendance(AttendanceProposal),
}
fn text(value: &mut Option<String>) -> Result<()> {
    if let Some(s) = value {
        *s = s.trim().into();
        if s.encode_utf16().count() > 20000 {
            return Err(Error::Invalid("Text is too long"));
        }
    }
    Ok(())
}
impl Proposal {
    pub fn clean(&mut self) -> Result<()> {
        match self {
            Self::Report(p) => p.clean(),
            Self::Logbook(p) => p.clean(),
            Self::Incident(p) => p.clean(),
            Self::Attendance(p) => {
                p.target_id = p.target_id.trim().into();
                if p.workflow != "attendance" || p.target_id.is_empty() {
                    return Err(Error::Invalid("Invalid attendance proposal"));
                }
                text(&mut p.notes)?;
                text(&mut p.teacher_explanation)
            }
        }
    }
    pub fn workflow(&self) -> &str {
        match self {
            Self::Report(_) => "report_comments",
            Self::Logbook(_) => "logbook",
            Self::Incident(_) => "discipline",
            Self::Attendance(_) => "attendance",
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Report(p) => &p.target_id,
            Self::Logbook(p) => p.target_id.as_str(),
            Self::Incident(p) => &p.target_id,
            Self::Attendance(p) => &p.target_id,
        }
    }
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum Snapshot {
    Report(Box<results::Report>),
    Book(logbook::Proposal),
    Mark(Box<Record>),
    Incident(Box<incidents::Snapshot>),
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub version: u32,
    pub reason: String,
    pub before: Proposal,
    pub proposal: Proposal,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub at: Instant,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_issuance_id: Option<String>,
    pub id: String,
    pub school_id: SchoolId,
    pub class_group_id: ClassId,
    pub student_ids: Vec<StudentId>,
    pub workflow: String,
    pub target_id: String,
    pub status: String,
    pub version: u32,
    pub base_version: u32,
    pub author_subject_id: SubjectId,
    pub reason: String,
    pub before: Proposal,
    pub proposal: Proposal,
    pub consequences: Vec<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub decided_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<SubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
    pub revisions: Vec<Revision>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correction_id: Option<String>,
    pub expected_version: u32,
    pub reason: String,
    pub proposal: Proposal,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decide {
    pub request_id: String,
    pub correction_id: String,
    pub expected_version: u32,
    #[serde(default)]
    pub confirm_consequences: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Publish,
    Approve,
    Reject,
    Withdraw,
}
impl Action {
    pub fn key(self) -> &'static str {
        match self {
            Self::Publish => "publishReportCommentCorrection",
            Self::Approve => "approveTeacherCorrection",
            Self::Reject => "rejectTeacherCorrection",
            Self::Withdraw => "withdrawTeacherCorrection",
        }
    }
    pub fn status(self) -> &'static str {
        match self {
            Self::Publish => "published",
            Self::Approve => "approved",
            Self::Reject => "rejected",
            Self::Withdraw => "withdrawn",
        }
    }
}
fn reason(s: &mut String) -> Result<()> {
    *s = s.trim().into();
    if s.is_empty() || s.encode_utf16().count() > 5000 {
        return Err(Error::Invalid("Invalid reason"));
    }
    Ok(())
}
impl Request {
    pub fn key(&self) -> &'static str {
        if self.correction_id.is_some() {
            "reviseTeacherCorrection"
        } else {
            "requestTeacherCorrection"
        }
    }
    pub fn clean(&mut self, revision: bool) -> Result<()> {
        request_id(&mut self.request_id)?;
        if revision != self.correction_id.is_some() {
            return Err(Error::Invalid("Invalid correction request"));
        }
        if let Some(id) = &mut self.correction_id {
            *id = id.trim().into();
            if id.is_empty() {
                return Err(Error::Invalid("Invalid correction ID"));
            }
        }
        reason(&mut self.reason)?;
        self.proposal.clean()
    }
}
impl Decide {
    pub fn clean(&mut self, action: Action) -> Result<()> {
        request_id(&mut self.request_id)?;
        self.correction_id = self.correction_id.trim().into();
        if self.correction_id.is_empty() || (action == Action::Reject) != self.reason.is_some() {
            return Err(Error::Invalid("Invalid decision"));
        }
        if let Some(s) = &mut self.reason {
            reason(s)?
        }
        Ok(())
    }
}
impl Correction {
    pub fn pending(&self, expected: u32) -> Result<()> {
        if self.status != "pending" || self.version != expected {
            return Err(Error::Conflict(
                "CORRECTION_VERSION_CONFLICT",
                "The request changed; reload it".into(),
            ));
        }
        Ok(())
    }
    pub fn revise(&mut self, proposal: Proposal, reason: String, now: Instant) -> Result<()> {
        self.revisions.push(Revision {
            version: self.version,
            reason: std::mem::replace(&mut self.reason, reason),
            before: self.before.clone(),
            proposal: std::mem::replace(&mut self.proposal, proposal),
            at: now,
        });
        self.status = "pending".into();
        self.decided_at = None;
        self.decided_by = None;
        self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn decide(
        &mut self,
        action: Action,
        by: SubjectId,
        reason: Option<String>,
        now: Instant,
    ) -> Result<()> {
        self.status = if self.workflow == "report_comments" && action == Action::Approve {
            "approved_pending_publication"
        } else {
            action.status()
        }
        .into();
        self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
        if action == Action::Publish {
            return Ok(());
        }
        self.decided_at = Some(now);
        self.decided_by = Some(by);
        self.rejection_reason = reason;
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MarkPayload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Record>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposal: Option<AttendanceProposal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<Record>,
    pub teacher_explanation: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub occurred_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub departed_at: Option<Instant>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::logbook::nullable_note"
    )]
    pub reason: Option<Option<String>>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MarkEvent {
    #[serde(serialize_with = "crate::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub action: String,
    pub payload: MarkPayload,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    pub workflow: Option<String>,
    pub status: Option<String>,
    pub class_group_id: Option<ClassId>,
    pub period_id: Option<String>,
    pub teacher_subject_id: Option<SubjectId>,
    pub student_id: Option<StudentId>,
    pub search: Option<String>,
    pub from: Option<Instant>,
    pub to: Option<Instant>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Checkpoint {
    pub request_id: String,
    pub record_id: String,
    pub expected_version: u32,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub occurred_at: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditMark {
    pub request_id: String,
    pub record_id: String,
    pub expected_version: u32,
    pub status: Mark,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::logbook::nullable_note"
    )]
    pub notes: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::logbook::nullable_note"
    )]
    pub reason: Option<Option<String>>,
}
impl EditMark {
    pub fn clean(&mut self) -> Result<()> {
        request_id(&mut self.request_id)?;
        if let Some(note) = &mut self.notes {
            text(note)?
        }
        if let Some(reason) = &mut self.reason {
            text(reason)?
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MarkResult {
    pub version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<Record>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub departed_at: Option<Instant>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportProposal {
    pub target_id: String,
    pub workflow: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::logbook::nullable_note"
    )]
    pub teacher_comment: Option<Option<String>>,
    pub sections: Vec<ReportField>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportField {
    pub section_id: String,
    pub comment: Option<String>,
}
impl ReportProposal {
    fn clean(&mut self) -> Result<()> {
        self.target_id = self.target_id.trim().into();
        if self.workflow != "report_comments" || self.target_id.is_empty() {
            return Err(Error::Invalid("Invalid report proposal"));
        }
        if let Some(value) = &mut self.teacher_comment {
            text(value)?
        }
        let mut seen = std::collections::HashSet::new();
        for s in &mut self.sections {
            s.section_id = assessments::required(&s.section_id)?;
            if !seen.insert(&s.section_id) {
                return Err(assessments::conflict(
                    "DUPLICATE_COMMENT",
                    "Each section may appear only once",
                ));
            }
            text(&mut s.comment)?
        }
        Ok(())
    }
    pub fn original(
        &self,
        report: &results::Report,
        allow: impl Fn(Option<&results::Section>) -> bool,
    ) -> Result<Self> {
        let mut official = self.clone();
        if self.teacher_comment.is_some() {
            if !allow(None) {
                return Err(Error::Forbidden);
            }
            official.teacher_comment = Some(report.teacher_comment.clone());
        }
        let fields = results::Section::flat(&report.section_results);
        for field in &mut official.sections {
            let s = fields
                .iter()
                .find(|s| s.section_id == field.section_id)
                .ok_or_else(|| {
                    assessments::conflict(
                        "REPORT_CARD_COMMENT_INVALID_SECTION",
                        "A section does not belong to this report",
                    )
                })?;
            if !allow(Some(s)) {
                return Err(Error::Forbidden);
            }
            field.comment = s.comment.clone()
        }
        Ok(official)
    }
    pub fn replace(&self, row: &mut results::Report) -> Result<()> {
        if let Some(comment) = &self.teacher_comment {
            row.teacher_comment = comment.clone()
        }
        results::Section::visit(&mut row.section_results, &mut |s| {
            if let Some(field) = self.sections.iter().find(|r| r.section_id == s.section_id) {
                s.comment = field.comment.clone().filter(|s| !s.trim().is_empty())
            }
        });
        row.revise()
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FeedbackEvent {
    #[serde(serialize_with = "crate::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub snapshot: results::Report,
    pub previous_snapshot: results::Report,
}
