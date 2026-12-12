use super::*;
use assessments::{Calculation, Mark, Sheet};
use assessments::{conflict, required};
use catalog::GradingPolicy;
use onboarding::curriculum::ReportModule;
use std::collections::{BTreeMap, HashMap, HashSet};
use teaching::Subject;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub section_id: String,
    pub section_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<AcademicSubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coefficient: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weighting_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_weight: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contributing_coefficient_sum: Option<f64>,
    #[serde(default)]
    pub order: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grading: Option<Calculation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average: Option<f64>,
    pub weight: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_section_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_subject_id: Option<OfferingId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub participant_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<usize>,
    #[serde(default)]
    pub sub_results: Vec<Section>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SubjectQuery {
    pub student_id: StudentId,
    pub period_id: String,
    pub subject_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_mark_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceQuery {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    pub occurrence_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: String,
    pub assessment_id: String,
    pub class_group_id: ClassId,
    pub title: String,
    pub subject: String,
    pub date: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub score: Option<f64>,
    pub coefficient: f64,
    pub out_of: f64,
    pub kind: assessments::Category,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SubjectTotals {
    pub subject: String,
    pub total: u32,
    pub graded: u32,
    #[serde(deserialize_with = "Option::deserialize")]
    pub average: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub total: u32,
    pub graded: u32,
    #[serde(deserialize_with = "Option::deserialize")]
    pub average: Option<f64>,
    pub subjects: Vec<SubjectTotals>,
    pub items: Vec<HistoryItem>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceMark {
    pub result_id: String,
    pub assessment_id: String,
    pub revision: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceSheet {
    pub assessment_id: String,
    pub revision: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attendance {
    pub present_count: u32,
    pub absence_count: u32,
    pub excused_absence_count: u32,
    pub late_count: u32,
    pub total: u32,
    pub attendance_rate: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    #[serde(default)]
    pub publication_history: Vec<Report>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revised_draft: Option<Box<Report>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregation: Option<Aggregation>,
    pub id: String,
    pub version: u32,
    pub source_marks: Vec<SourceMark>,
    pub pending_correction_ids: Vec<String>,
    pub source_assessments: Vec<SourceSheet>,
    pub pending_assessment_ids: Vec<String>,
    pub calculation_stale: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grading: Option<Calculation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grading_policy_revision: Option<u32>,
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
    pub report_configuration_revision: u32,
    pub student_id: StudentId,
    pub class_group_id: ClassId,
    pub period_id: String,
    pub attendance_summary: Attendance,
    pub assessment_result_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overall_average: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_size: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pass_threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub principal_comment: Option<String>,
    pub status: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub generated_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub published_at: Option<Instant>,
    pub section_results: Vec<Section>,
}

pub struct Contribution {
    pub sheet: Sheet,
    pub mark: Mark,
    pub subject: AcademicSubjectId,
    pub rank: Option<(usize, usize)>,
}
impl Contribution {
    pub fn date(&self) -> Option<Instant> {
        self.sheet.starts_at.or(self.sheet.due_at)
    }
}
impl Section {
    pub fn lookup<'a>(sections: &'a [Section], id: &str) -> Option<&'a Section> {
        for section in sections {
            if section.section_kind == "subject"
                && (section
                    .subject_id
                    .as_ref()
                    .is_some_and(|s| s.as_str() == id)
                    || section
                        .class_subject_id
                        .as_ref()
                        .is_some_and(|s| s.as_str() == id))
            {
                return Some(section);
            }
            if let Some(s) = Self::lookup(&section.sub_results, id) {
                return Some(s);
            }
        }
        None
    }
    pub fn subject(
        subject: &Subject,
        offer: OfferingId,
        policy: Option<&GradingPolicy>,
        value: Option<f64>,
    ) -> Result<Self> {
        let module_id = subject.report_module_id.clone();
        let grading = value
            .zip(policy)
            .map(|(v, p)| Calculation::describe(v, p))
            .transpose()?;
        let coefficient = subject.workload.coefficient;
        Ok(Self {
            section_id: format!("subject:{}", subject.id),
            section_kind: "subject".into(),
            subject_id: Some(subject.id.clone()),
            parent_section_id: policy
                .and_then(|_| module_id.as_ref().map(|id| format!("module:{id}"))),
            module_id,
            coefficient,
            weighting_mode: None,
            explicit_weight: None,
            contributing_coefficient_sum: None,
            order: if policy.is_some() {
                subject.report_order
            } else {
                0
            },
            name: subject.name.clone(),
            average: grading.as_ref().map(|c| c.reported_value),
            weight: grading.as_ref().and(coefficient).unwrap_or(0.0),
            grading,
            class_subject_id: Some(offer),
            comment: None,
            participant_count: None,
            rank: None,
            sub_results: vec![],
        })
    }
    pub fn weighted(rows: &[Self]) -> (f64, Option<f64>) {
        let weight = rows.iter().map(|s| s.weight).sum::<f64>();
        let value = (weight > 0.).then(|| {
            rows.iter()
                .filter_map(|s| s.grading.as_ref().map(|g| g.value * s.weight))
                .sum::<f64>()
                / weight
        });
        (weight, value)
    }
    pub fn group(
        modules: &[ReportModule],
        leaves: Vec<Self>,
        policy: Option<&GradingPolicy>,
    ) -> Result<Vec<Self>> {
        if policy.is_some()
            && leaves.iter().any(|s| {
                s.module_id
                    .as_ref()
                    .is_some_and(|id| !modules.iter().any(|m| m.id == *id))
            })
        {
            return Err(assessments::conflict(
                "REPORT_MODULE_SCOPE_INVALID",
                "Every assigned module must belong to the report level and year",
            ));
        }
        let mut out = vec![];
        for m in modules {
            let sub_results = leaves
                .iter()
                .filter(|s| s.module_id.as_ref() == Some(&m.id))
                .cloned()
                .collect::<Vec<_>>();
            if sub_results.is_empty() {
                continue;
            }
            let (sum, value) = Self::weighted(&sub_results);
            let grading = value
                .zip(policy)
                .map(|(v, p)| Calculation::describe(v, p))
                .transpose()?;
            let weight = if grading.is_none() {
                0.0
            } else if m.weighting_mode == "explicit" {
                m.explicit_weight.ok_or(Error::Storage)?
            } else {
                sum
            };
            out.push(Self {
                section_id: format!("module:{}", m.id),
                section_kind: "module".into(),
                module_id: Some(m.id.clone()),
                subject_id: None,
                coefficient: None,
                weighting_mode: policy.map(|_| m.weighting_mode.clone()),
                explicit_weight: policy.and(m.explicit_weight),
                contributing_coefficient_sum: policy.map(|_| sum),
                order: if policy.is_some() { m.order } else { 0 },
                name: m.name.clone(),
                average: grading.as_ref().map(|c| c.reported_value),
                grading,
                weight,
                parent_section_id: None,
                class_subject_id: None,
                comment: None,
                participant_count: None,
                rank: None,
                sub_results,
            });
        }
        out.extend(leaves.into_iter().filter(|s| s.module_id.is_none()));
        Ok(out)
    }
}
type Weights = BTreeMap<String, f64>;
pub struct Page {
    pub student: StudentId,
    pub limit: usize,
    pub after: Option<(String, String)>,
    pub subject: Option<String>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceReport {
    pub period_id: String,
    pub result_id: String,
    pub version: u32,
    pub source_version: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Aggregation {
    pub source: String,
    pub source_period_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_weights_by_period_id: Option<Weights>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_report_versions: Option<Vec<SourceReport>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Generate {
    pub id: String,
    pub student_id: StudentId,
    pub period_id: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub generated_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aggregation: Option<Aggregation>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Publish {
    pub id: String,
    pub student_id: StudentId,
    pub period_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed_grading_revision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed_draft_version: Option<u32>,
    pub reviewed_report_configuration_revision: u32,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub published_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SectionComment {
    pub section_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comments {
    pub request_id: String,
    pub id: String,
    pub expected_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teacher_comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sections: Option<Vec<SectionComment>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RosterQuery {
    pub class_group_id: ClassId,
    pub period_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl Section {
    pub fn flat(sections: &[Section]) -> Vec<&Section> {
        let mut out = vec![];
        for s in sections {
            out.push(s);
            out.extend(Self::flat(&s.sub_results))
        }
        out
    }
    pub fn visit(sections: &mut [Section], apply: &mut impl FnMut(&mut Section)) {
        for s in sections {
            apply(s);
            Self::visit(&mut s.sub_results, apply)
        }
    }
    pub fn preserve(sections: &mut [Section], prior: &Report, revision: u32) -> Result<()> {
        let mut comments = Self::flat(&prior.section_results)
            .into_iter()
            .filter(|s| s.comment.is_some())
            .map(|s| (s.section_id.clone(), s))
            .collect::<HashMap<_, _>>();
        Self::visit(sections, &mut |s| {
            if let Some(old) = comments.get(&s.section_id)
                && old.section_kind == s.section_kind
                && old.class_subject_id == s.class_subject_id
            {
                s.comment = old.comment.clone();
                comments.remove(&s.section_id);
            }
        });
        if comments
            .values()
            .any(|s| s.section_kind != "module" || prior.report_configuration_revision == revision)
        {
            return Err(conflict(
                "REPORT_CARD_COMMENT_REMAP_REQUIRED",
                "Clear or reconcile comments whose section identity changed before regenerating",
            ));
        }
        Ok(())
    }
}
impl Report {
    pub fn published(&self) -> bool {
        self.status == "published"
    }
    pub fn current(&self) -> &Report {
        self.revised_draft.as_deref().unwrap_or(self)
    }
    pub fn snapshot(&self) -> Self {
        let mut value = self.clone();
        value.publication_history.clear();
        value.revised_draft = None;
        value
    }
    pub fn revise(&mut self) -> Result<()> {
        self.version = self.version.checked_add(1).ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn invalidate(&mut self) -> Result<bool> {
        let draft = if self.published() {
            let Some(value) = self.revised_draft.as_deref_mut() else {
                return Ok(false);
            };
            value
        } else {
            self
        };
        draft.calculation_stale = true;
        draft.rank = None;
        draft.revise()?;
        Ok(true)
    }
    pub fn patch(
        &mut self,
        input: &Comments,
        allow: impl Fn(Option<&Section>) -> bool,
    ) -> Result<()> {
        let bad = || {
            conflict(
                "REPORT_CARD_COMMENT_INVALID_SECTION",
                "Specify each section in this report at most once",
            )
        };
        if let Some(patches) = &input.sections {
            if patches.is_empty() {
                return Err(Error::Invalid("At least one section is required"));
            }
            let mut seen = HashSet::new();
            let sections = Section::flat(&self.section_results);
            for patch in patches {
                if !seen.insert(&patch.section_id) {
                    return Err(bad());
                }
                let item = sections
                    .iter()
                    .find(|s| s.section_id == patch.section_id)
                    .ok_or_else(bad)?;
                if !allow(Some(item)) {
                    return Err(Error::Forbidden);
                }
            }
            Section::visit(&mut self.section_results, &mut |s| {
                if let Some(patch) = patches.iter().find(|r| r.section_id == s.section_id) {
                    s.comment = patch
                        .comment
                        .as_deref()
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(str::to_owned);
                }
            });
        } else {
            if !allow(None) {
                return Err(Error::Forbidden);
            }
            self.teacher_comment = Some(required(
                input.teacher_comment.as_deref().unwrap_or_default(),
            )?);
        }
        Ok(())
    }
    pub fn validate_review(&self, review: &Publish) -> Result<()> {
        let draft = self.current();
        let matches = review.reviewed_grading_revision == draft.grading_policy_revision
            && review.reviewed_draft_version == Some(draft.version);
        if self.revised_draft.is_some() {
            if !matches {
                return Err(conflict(
                    "GRADING_REVIEW_REQUIRED",
                    "Review the current revised draft before republishing",
                ));
            }
            if draft.calculation_stale {
                return Err(stale());
            }
        }
        if !matches
            || draft.published()
            || draft.calculation_stale
            || review.reviewed_report_configuration_revision != draft.report_configuration_revision
        {
            return Err(conflict(
                "REPORT_REVIEW_REQUIRED",
                "Generate and review the current report draft before publication",
            ));
        }
        Ok(())
    }
    pub fn publish(mut self, at: Instant) -> Self {
        let mut result = if let Some(mut next) = self.revised_draft.take() {
            self.publication_history.push(self.snapshot());
            next.publication_history = self.publication_history;
            *next
        } else {
            self
        };
        result.status = "published".into();
        result.published_at = Some(at);
        result
    }
}
pub fn stale() -> Error {
    conflict(
        "REPORT_CARD_SOURCE_REVISION_CONFLICT",
        "Regenerate the report from the current evaluation sheets and submitted marks",
    )
}

// Ranked scores use the displayed values. A tie skips the next place.
// Existing publications count towards the cohort but retain their snapshots.
pub fn rank_cohort(rows: &mut [Report]) -> Result<()> {
    let mut groups: HashMap<String, Vec<(String, f64)>> = HashMap::new();
    for r in rows
        .iter()
        .map(Report::current)
        .filter(|r| !r.calculation_stale)
    {
        if let Some(score) = r.overall_average {
            groups
                .entry(String::new())
                .or_default()
                .push((r.id.clone(), score))
        }
        for section in Section::flat(&r.section_results) {
            if let Some(score) = section.average {
                groups
                    .entry(section.section_id.clone())
                    .or_default()
                    .push((r.id.clone(), score))
            }
        }
    }
    let ranks = groups
        .into_iter()
        .map(|(key, v)| (key, assessments::competition(v)))
        .collect::<HashMap<_, _>>();
    for report in rows {
        let r = if report.published() {
            let Some(draft) = report.revised_draft.as_deref_mut() else {
                continue;
            };
            draft
        } else {
            report
        };
        let score = |key: &str| {
            ranks
                .get(key)
                .and_then(|group| group.get(&r.id))
                .copied()
                .unzip()
        };
        let mut changed = score("") != (r.rank, r.class_size);
        (r.rank, r.class_size) = score("");
        Section::visit(&mut r.section_results, &mut |s| {
            let standing = score(&s.section_id);
            changed |= standing != (s.rank, s.participant_count);
            (s.rank, s.participant_count) = standing;
        });
        if changed {
            r.revise()?
        }
    }
    Ok(())
}
impl Aggregation {
    pub fn subject_average(&self, prior: &[Report], subject: &AcademicSubjectId) -> Option<f64> {
        let mut sum = 0.;
        let mut weights = 0.;
        for source in prior {
            let section = Section::flat(&source.section_results)
                .into_iter()
                .find(|s| s.class_subject_id.is_some() && s.subject_id.as_ref() == Some(subject));
            if let Some(value) =
                section.and_then(|s| s.grading.as_ref().map(|g| g.value).or(s.average))
            {
                let weight = self
                    .period_weights_by_period_id
                    .as_ref()
                    .and_then(|map| map.get(&source.period_id))
                    .copied()
                    .unwrap_or(1.);
                sum += weight * value;
                weights += weight
            }
        }
        (weights > 0.).then(|| sum / weights)
    }
}
