use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: String,
    pub campaign_id: String,
    pub class_group_id: ClassId,
    pub class_subject_id: OfferingId,
    pub teacher_assignment_id: String,
    pub teacher_id: ActorId,
    pub subject_id: AcademicSubjectId,
    pub class_name_snapshot: String,
    pub subject_name_snapshot: String,
    pub teacher_name_snapshot: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme_draft: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub id: String,
    pub campaign_id: String,
    pub target_id: String,
    pub student_id: StudentId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completing_guardian_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub completed_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Submission {
    pub request_id: String,
    pub campaign_id: String,
    pub target_id: String,
    pub student_id: StudentId,
    pub answers: Answers,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub request_id: String,
    pub campaign_id: String,
    pub target_id: String,
    pub theme_draft: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub id: String,
    pub slot_id: String,
    pub campaign_id: String,
    pub target_id: String,
    pub answers: Answers,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub campaign_id: String,
    pub target_id: String,
    pub slot_id: String,
    pub student_id: StudentId,
    pub status: String,
    pub already_completed: bool,
}
impl Slot {
    pub fn state(&self, round: &Campaign, guardian: &ActorId, active: bool) -> &'static str {
        if self.completed_at.is_some() {
            if self.completing_guardian_id.as_ref() == Some(guardian) {
                "completed"
            } else {
                "already_completed"
            }
        } else if !active {
            "revoked"
        } else if round.status == State::Open {
            "open"
        } else {
            "closed"
        }
    }
    pub fn receipt(&self) -> Receipt {
        Receipt {
            campaign_id: self.campaign_id.clone(),
            target_id: self.target_id.clone(),
            student_id: self.student_id.clone(),
            slot_id: self.id.clone(),
            status: "completed".into(),
            already_completed: self.completed_at.is_some(),
        }
    }
}
impl Submission {
    pub fn validate(&self, form: &Frozen) -> Result<()> {
        if self.comment.is_some() && !form.allow_comment {
            return Err(fail(DISABLED, "Comments are disabled for this campaign"));
        }
        if self.answers.len() != form.questions.len()
            || form
                .questions
                .iter()
                .any(|q| match self.answers.get(&q.id) {
                    Some(Answer::Score(1..=5)) => false,
                    Some(Answer::Other(s)) if s == "cannot_assess" => false,
                    _ => true,
                })
        {
            return Err(fail(
                ANSWER,
                "Each template question requires a 1-5 score or cannot_assess",
            ));
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub comment: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
