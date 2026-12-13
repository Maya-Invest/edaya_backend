use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewValue {
    #[serde(deserialize_with = "Option::deserialize")]
    pub score: Option<f64>,
    pub designation: Designation,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub status: Option<Option<Compliance>>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Values {
    #[serde(deserialize_with = "Option::deserialize")]
    pub score: Option<f64>,
    pub designation: Designation,
    #[serde(deserialize_with = "Option::deserialize")]
    pub status: Option<Compliance>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proposal {
    pub result_id: String,
    pub proposed: NewValue,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_grading_revision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correction_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<u32>,
    pub reason: String,
    pub changes: Vec<Proposal>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub result_id: String,
    pub student_id: StudentId,
    pub revision: u32,
    pub before: Values,
    pub proposed: Values,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub version: u32,
    pub reason: String,
    pub changes: Vec<Change>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Correction {
    pub id: String,
    pub school_id: SchoolId,
    pub assessment_id: String,
    pub status: String,
    pub version: u32,
    pub base_revision: u32,
    pub base_grading_revision: u32,
    pub author_subject_id: SubjectId,
    pub reason: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    pub changes: Vec<Change>,
    pub revisions: Vec<Revision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<SubjectId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub decided_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decide {
    pub request_id: String,
    pub correction_id: String,
    pub expected_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Approve,
    Reject,
    Withdraw,
}
impl Action {
    pub fn key(self) -> &'static str {
        match self {
            Self::Approve => "approveAssessmentMarksCorrection",
            Self::Reject => "rejectAssessmentMarksCorrection",
            Self::Withdraw => "withdrawAssessmentMarksCorrection",
        }
    }
    pub fn status(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject => "rejected",
            Self::Withdraw => "withdrawn",
        }
    }
}
impl Request {
    pub fn clean(&mut self, revise: bool) -> Result<()> {
        request_id(&mut self.request_id)?;
        self.reason = required(&self.reason)?;
        self.assessment_id = required(&self.assessment_id)?;
        if self.expected_version.is_some() != revise
            || self.correction_id.is_some() != revise
            || !(1..=500).contains(&self.changes.len())
        {
            return Err(Error::Invalid("Invalid correction request"));
        }
        for row in &mut self.changes {
            row.result_id = required(&row.result_id)?;
            row.proposed.notes = row.proposed.notes.as_deref().map(required).transpose()?;
        }
        Ok(())
    }
}
impl Correction {
    pub fn pending(&self, version: u32) -> Result<()> {
        if self.version != version {
            return Err(conflict(
                "MARKS_CORRECTION_VERSION_CONFLICT",
                "The correction changed. Reload it",
            ));
        }
        if self.status != "pending" {
            return Err(conflict(
                "MARKS_CORRECTION_NOT_PENDING",
                "This correction has already been resolved",
            ));
        }
        Ok(())
    }
    pub fn revise(
        &mut self,
        reason: String,
        changes: Vec<Change>,
        base_revision: u32,
        base_grading_revision: u32,
        now: Instant,
    ) -> Result<()> {
        self.revisions.push(Revision {
            version: self.version,
            reason: std::mem::replace(&mut self.reason, reason),
            changes: std::mem::replace(&mut self.changes, changes),
            at: now,
        });
        self.base_revision = base_revision;
        self.base_grading_revision = base_grading_revision;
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
        self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
        self.status = action.status().into();
        self.decided_by = Some(by);
        self.decided_at = Some(now);
        self.rejection_reason = reason;
        Ok(())
    }
}
