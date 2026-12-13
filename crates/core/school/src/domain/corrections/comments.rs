use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportProposal {
    pub target_id: String,
    pub workflow: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::domain::school_life::logbook::nullable_note"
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
    pub(super) fn clean(&mut self) -> Result<()> {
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub at: Instant,
    pub subject_id: SubjectId,
    pub snapshot: results::Report,
    pub previous_snapshot: results::Report,
}
