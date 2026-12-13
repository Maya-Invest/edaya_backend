use super::*;

use crate::domain::reporting::results::Report;
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Signer {
    pub teacher_id: ActorId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_attachment_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReportFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub annual: Option<Annual>,
    pub result: Report,
    pub period_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_of_birth: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nationality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    pub teachers: BTreeMap<String, Vec<Signer>>,
    pub homeroom: Vec<Signer>,
    pub peers: Vec<f64>,
}

impl Report {
    pub fn apply_feedback(&mut self, update: &Report) {
        if self.grading.is_none()
            && self.grading_policy_revision.is_none()
            && self.revised_draft.is_none()
            && self.aggregation.is_none()
        {
            *self = update.clone();
            return;
        }
        self.teacher_comment.clone_from(&update.teacher_comment);
        self.principal_comment.clone_from(&update.principal_comment);
        let sections = results::Section::flat(&update.section_results);
        results::Section::visit(&mut self.section_results, &mut |s| {
            if let Some(previous) = sections.iter().find(|row| row.section_id == s.section_id) {
                s.comment.clone_from(&previous.comment);
            }
        })
    }
    pub fn peers(&self, peers: &[Self]) -> Vec<f64> {
        let mut values = Vec::new();
        for peer in peers.iter().filter(|p| {
            p.published()
                && p.report_configuration_revision == self.report_configuration_revision
                && p.grading_policy_revision == self.grading_policy_revision
        }) {
            let Some(item) = std::iter::once(peer)
                .chain(&peer.publication_history)
                .find(|p| {
                    p.published()
                        && !p.calculation_stale
                        && p.report_configuration_revision == self.report_configuration_revision
                        && p.grading_policy_revision == self.grading_policy_revision
                        && p.grading.as_ref().map(|g| (&g.scale_id, g.maximum))
                            == self.grading.as_ref().map(|g| (&g.scale_id, g.maximum))
                })
            else {
                return Vec::new();
            };
            if let Some(value) = item
                .grading
                .as_ref()
                .map(|g| g.value)
                .or(item.overall_average)
            {
                values.push(value)
            }
        }
        values
    }
}
use crate::domain::assessments::Calculation;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptLine {
    pub period: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grading: Option<Calculation>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Annual {
    pub periods: Vec<Contributor>,
    pub subjects: BTreeMap<String, AcademicSubjectId>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Contributor {
    pub period: SourcePeriod,
    pub result: Report,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourcePeriod {
    pub id: String,
    pub name: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub start_date: Instant,
}
