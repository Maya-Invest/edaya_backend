use super::*;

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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub generated_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub published_at: Option<Instant>,
    pub section_results: Vec<Section>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Generate {
    pub id: String,
    pub student_id: StudentId,
    pub period_id: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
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
        serialize_with = "crate::domain::people::optional_instant"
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
