use super::*;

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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
