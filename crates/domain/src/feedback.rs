//! Feedback is confidential. Each eligible student has one shared slot per target.
//! Results count distinct linked guardian accounts independently for each question.
use super::*;
use std::collections::{BTreeMap, HashSet};
type Moment = Instant;
pub type Answers = BTreeMap<String, Answer>;
pub type Counts = BTreeMap<u8, usize>;
pub const INVALID: &str = "FAMILY_FEEDBACK_LIFECYCLE_INVALID";
pub const INELIGIBLE: &str = "FAMILY_FEEDBACK_ELIGIBILITY_DENIED";
pub const ANSWER: &str = "FAMILY_FEEDBACK_ANSWER_INVALID";
pub const DISABLED: &str = "FAMILY_FEEDBACK_COMMENTS_DISABLED";
pub const TEMPLATE: &str = "FAMILY_FEEDBACK_TEMPLATE_INVALID";
pub const CLASS: &str = "FAMILY_FEEDBACK_CLASSES_REQUIRED";
pub const MISSING: &str = "FAMILY_FEEDBACK_NOT_FOUND";
pub const NO_TARGETS: &str = "FAMILY_FEEDBACK_NO_TARGETS";
pub const NO_SLOTS: &str = "FAMILY_FEEDBACK_NO_ELIGIBLE_SLOTS";
pub const CLOSED: &str = "FAMILY_FEEDBACK_CLOSED";
pub const PURGED: &str = "FAMILY_FEEDBACK_PURGED";
pub fn fail(code: &'static str, message: &str) -> Error {
    Error::Conflict(code, message.into())
}
fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Draft,
    Scheduled,
    Open,
    Closed,
    Cancelled,
    Published,
    Archived,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Answer {
    Score(u8),
    Other(String),
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub order: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub questions: Vec<Question>,
    pub allow_comment: bool,
    pub is_default: bool,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub archived_at: Option<Instant>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Frozen {
    pub template_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub allow_comment: bool,
    pub questions: Vec<Question>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormEdit {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub description: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<Question>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_comment: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Campaign {
    pub id: String,
    pub title: String,
    pub status: State,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_period_id: Option<String>,
    pub template_id: String,
    pub class_group_ids: Vec<ClassId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub opens_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub closes_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub opened_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub closed_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub cancelled_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub published_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub archived_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub answers_purged_at: Option<Instant>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoundEdit {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub academic_period_id: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_ids: Option<Vec<ClassId>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub opens_at: Option<Option<Moment>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub closes_at: Option<Option<Moment>>,
}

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
        serialize_with = "crate::people::optional_instant"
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
    #[serde(serialize_with = "crate::serialize_instant")]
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

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tally {
    pub question_id: String,
    pub question_label: String,
    pub suppressed: bool,
    pub n_scored: usize,
    pub n_cannot_assess: usize,
    pub distribution: Counts,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Aggregate {
    pub eligible_slot_count: usize,
    pub completed_slot_count: usize,
    pub response_rate: f64,
    pub overall_suppressed: bool,
    pub questions: Vec<Tally>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub themes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub target_id: String,
    pub campaign_id: String,
    pub teacher_id: ActorId,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub published_at: Instant,
    pub published_by_staff_id: ActorId,
    pub payload: Aggregate,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_period_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub campaign_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_ids: Option<Vec<ClassId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<OfferingId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_id: Option<ActorId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<State>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub code: String,
    pub class_group_id: ClassId,
    pub class_name: String,
    pub class_subject_id: OfferingId,
    pub subject_name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub campaign_id: String,
    pub class_count: usize,
    pub target_count: usize,
    pub eligible_student_count: usize,
    pub eligible_slot_count: usize,
    pub completed_slot_count: usize,
    pub warnings: Vec<Warning>,
    pub blockers: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub eligible_slot_count: usize,
    pub completed_slot_count: usize,
    pub comment_count: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Round {
    #[serde(flatten)]
    pub campaign: Campaign,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<Frozen>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(untagged)]
pub enum Outcome {
    Id(String),
    Submitted(Receipt),
}

pub fn clean(s: &str, max: usize) -> Result<String> {
    let v = s.trim();
    if v.is_empty() || v.encode_utf16().count() > max {
        return Err(Error::Invalid("Invalid feedback text"));
    }
    Ok(v.into())
}
impl Template {
    pub fn apply(&mut self, edit: FormEdit, now: Instant) -> Result<()> {
        if self.archived_at.is_some() {
            return Err(fail(INVALID, "Archived templates cannot be edited"));
        }
        self.title = clean(&edit.title.unwrap_or_else(|| self.title.clone()), 200)?;
        if let Some(v) = edit.description {
            self.description = v.map(|s| clean(&s, 1000)).transpose()?
        }
        self.allow_comment = edit.allow_comment.unwrap_or(self.allow_comment);
        self.is_default = edit.is_default.unwrap_or(self.is_default);
        if let Some(q) = edit.questions {
            self.questions = q
        }
        if !(1..=20).contains(&self.questions.len()) {
            return Err(Error::Invalid("Expected between 1 and 20 questions"));
        }
        let mut ids = HashSet::new();
        for q in &mut self.questions {
            q.id = clean(&q.id, 80)?;
            q.label = clean(&q.label, 500)?;
            if let Some(s) = &q.description {
                q.description = Some(clean(s, 1000)?)
            }
            if !ids.insert(q.id.clone()) {
                return Err(Error::Invalid("Question IDs must be unique"));
            }
        }
        self.updated_at = now;
        Ok(())
    }
    pub fn freeze(&self) -> Frozen {
        Frozen {
            template_id: self.id.clone(),
            title: self.title.clone(),
            description: self.description.clone(),
            allow_comment: self.allow_comment,
            questions: self.questions.clone(),
        }
    }
}
impl Campaign {
    pub fn editable(&self) -> bool {
        matches!(self.status, State::Draft | State::Scheduled)
    }
    pub fn window(&self) -> Result<()> {
        if self.status == State::Scheduled && (self.opens_at.is_none() || self.closes_at.is_none())
        {
            return Err(fail(INVALID, "A schedule requires opensAt and closesAt"));
        }
        if self
            .opens_at
            .zip(self.closes_at)
            .is_some_and(|(a, b)| a >= b)
        {
            return Err(fail(INVALID, "closesAt must be after opensAt"));
        }
        Ok(())
    }
    pub fn change(&mut self, to: State, at: Instant) -> Result<()> {
        use State::*;
        match (self.status, to) {
            (Draft, Scheduled) => {}
            (Draft | Scheduled, Open) => {
                if self.closes_at.is_some_and(|v| at >= v) {
                    return Err(fail(CLOSED, "The campaign cutoff has already passed"));
                }
                self.opened_at = Some(at);
                self.opens_at.get_or_insert(at);
            }
            (Open, Closed) => self.closed_at = Some(at),
            (Draft | Scheduled | Open, Cancelled) => self.cancelled_at = Some(at),
            (Closed, Published) => {
                self.raw_available()?;
                self.published_at = Some(at)
            }
            (Cancelled | Published, Archived) => self.archived_at = Some(at),
            _ => return Err(fail(INVALID, "Invalid campaign transition")),
        }
        self.status = to;
        self.updated_at = at;
        self.window()
    }
    pub fn raw_available(&self) -> Result<()> {
        if self.answers_purged_at.is_some() {
            return Err(fail(PURGED, "Raw answers have already been deleted"));
        }
        Ok(())
    }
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
pub fn aggregate(
    form: &Frozen,
    rows: &[(SubjectId, Answers)],
    counts: &Count,
    themes: Option<String>,
) -> Aggregate {
    let mut questions = Vec::new();
    let mut ordered = form.questions.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|q| q.order);
    for q in ordered {
        let mut subjects = HashSet::new();
        let mut n_cannot_assess = 0;
        let mut n_scored = 0;
        let mut distribution = Counts::from([(1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]);
        for (subject, answers) in rows {
            match answers.get(&q.id) {
                Some(Answer::Score(v @ 1..=5)) => {
                    subjects.insert(subject);
                    n_scored += 1;
                    *distribution.entry(*v).or_default() += 1;
                }
                Some(Answer::Other(v)) if v == "cannot_assess" => n_cannot_assess += 1,
                _ => {}
            }
        }
        let suppressed = subjects.len() < 10;
        if suppressed {
            n_cannot_assess = 0;
            n_scored = 0;
            for v in distribution.values_mut() {
                *v = 0
            }
        }
        questions.push(Tally {
            question_id: q.id.clone(),
            question_label: q.label.clone(),
            n_scored,
            n_cannot_assess,
            suppressed,
            distribution,
        });
    }
    Aggregate {
        eligible_slot_count: counts.eligible_slot_count,
        completed_slot_count: counts.completed_slot_count,
        response_rate: counts.completed_slot_count as f64
            / counts.eligible_slot_count.max(1) as f64,
        overall_suppressed: questions.iter().any(|q| q.suppressed),
        questions,
        themes,
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub comment: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn siblings_share_the_scorer_threshold_but_keep_separate_votes() {
        let form = Frozen {
            template_id: "a".into(),
            title: "T".into(),
            description: None,
            allow_comment: true,
            questions: ["a", "b"]
                .into_iter()
                .enumerate()
                .map(|(i, id)| Question {
                    id: id.into(),
                    order: i as u32,
                    label: id.into(),
                    description: None,
                })
                .collect(),
        };
        let counts = Count {
            eligible_slot_count: 15,
            completed_slot_count: 11,
            comment_count: 0,
        };
        let mut votes = (0..11)
            .map(|i| {
                (
                    SubjectId::new(&format!("u{}", i % 9)).unwrap(),
                    Answers::from([
                        ("a".into(), Answer::Score(4)),
                        ("b".into(), Answer::Score(3)),
                    ]),
                )
            })
            .collect::<Vec<_>>();
        let result = aggregate(&form, &votes, &counts, None);
        assert!(
            result.questions.iter().all(|q| q.suppressed
                && q.n_scored == 0
                && q.distribution.values().all(|n| *n == 0))
        );
        votes[10].0 = SubjectId::new("another").unwrap();
        votes[10]
            .1
            .insert("b".into(), Answer::Other("cannot_assess".into()));
        let result = aggregate(&form, &votes, &counts, None);
        assert!(result.overall_suppressed && result.questions[1].suppressed);
        assert_eq!(result.questions[1].n_cannot_assess, 0);
        assert_eq!(result.questions[0].distribution[&4], 11);
        assert_eq!(result.questions[0].n_scored, 11);
        assert!(!result.questions[0].suppressed);
    }
}
