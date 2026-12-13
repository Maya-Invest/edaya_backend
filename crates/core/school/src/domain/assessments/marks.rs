use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub kind: String,
    pub value: f64,
    pub maximum: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mention {
    pub id: String,
    pub code: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Calculation {
    pub policy_revision: u32,
    pub scale_id: String,
    pub scale_revision: u32,
    pub maximum: f64,
    pub decimal_places: u8,
    pub rounding_mode: String,
    pub value: f64,
    pub reported_value: f64,
    pub mention: Mention,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    pub id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<Designation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Compliance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub assessment_id: String,
    pub revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_entry: Option<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calculation: Option<Calculation>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<Designation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Compliance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Single {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_grading_revision: Option<u32>,
    pub id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub designation: Option<Designation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Compliance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_grading_revision: Option<u32>,
    pub results: Vec<Input>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Submit {
    pub request_id: String,
    pub assessment_id: String,
    pub expected_revision: u32,
}
impl Mark {
    pub fn complete(&self) -> bool {
        self.score.is_some()
            || matches!(
                self.designation,
                Some(Designation::Absent | Designation::Exempt)
            )
    }
    pub fn validate(&self, sheet: &Sheet) -> Result<()> {
        match (self.designation, self.score) {
            (Some(Designation::Scored), None) => Err(conflict(
                "MARK_SCORE_REQUIRED",
                "A scored mark requires a numeric score",
            )),
            (Some(Designation::Absent | Designation::Exempt), Some(_)) => Err(conflict(
                "MARK_SCORE_NOT_ALLOWED",
                "Absent and exempt marks must not carry a score",
            )),
            (_, Some(v)) if v < 0.0 || !v.is_finite() => Err(Error::Invalid("Invalid score")),
            (_, Some(v)) if v > sheet.max_score => Err(conflict(
                "SCORE_EXCEEDS_MAX_SCORE",
                "score must not exceed assessment maxScore",
            )),
            _ => Ok(()),
        }
    }
    pub fn advance(&mut self) -> Result<()> {
        self.revision = self.revision.checked_add(1).ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn values(&self) -> Values {
        Values {
            score: self.score,
            designation: self.designation.unwrap_or(Designation::Scored),
            notes: self.notes.clone(),
            status: self.status,
        }
    }
    pub fn capture(&mut self, sheet: &Sheet, policy: Option<&GradingPolicy>) -> Result<()> {
        self.validate(sheet)?;
        self.original_entry = self.score.map(|value| Entry {
            kind: "numeric".into(),
            value,
            maximum: sheet.max_score,
        });
        self.calculation = match (&self.original_entry, policy) {
            (Some(entry), Some(policy)) => Some(Calculation::describe(
                entry.value / entry.maximum * policy.scale.max_score,
                policy,
            )?),
            _ => None,
        };
        Ok(())
    }
    pub fn propose(
        &self,
        data: &NewValue,
        sheet: &Sheet,
        policy: Option<&GradingPolicy>,
    ) -> Result<Self> {
        let mut row = self.clone();
        row.notes = data.notes.as_deref().map(required).transpose()?;
        row.status = data.status.unwrap_or(self.status);
        row.designation = Some(data.designation);
        row.score = data.score;
        row.validate(sheet)?;
        if row.score != self.score || row.designation != self.designation {
            row.capture(sheet, policy)?
        }
        if row.values() == self.values() {
            return Err(conflict(
                "MARKS_CORRECTION_UNCHANGED",
                "Each proposal must change a mark",
            ));
        }
        Ok(row)
    }
    pub fn approve(
        &mut self,
        change: &Change,
        sheet: &Sheet,
        policy: Option<&GradingPolicy>,
    ) -> Result<()> {
        if self.revision != change.revision
            || self.values() != change.before
            || self.student_id != change.student_id
            || self.assessment_id != sheet.id
            || self.id != change.result_id
        {
            return Err(conflict(
                "MARKS_REVISION_CONFLICT",
                "A source mark changed. Submit a new correction",
            ));
        }
        let v = &change.proposed;
        *self = self.propose(
            &NewValue {
                score: v.score,
                designation: v.designation,
                notes: v.notes.clone(),
                status: Some(v.status),
            },
            sheet,
            policy,
        )?;
        self.advance()
    }
}
