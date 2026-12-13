use super::*;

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
pub(super) fn text(value: &mut Option<String>) -> Result<()> {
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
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

fn reason(s: &mut String) -> Result<()> {
    *s = s.trim().into();
    if s.is_empty() || s.encode_utf16().count() > 5000 {
        return Err(Error::Invalid("Invalid reason"));
    }
    Ok(())
}
