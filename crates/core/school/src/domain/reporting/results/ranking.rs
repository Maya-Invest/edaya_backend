use super::*;
use crate::domain::assessments::{self as grades, Stage};

impl EvaluationSet {
    pub(crate) fn live_rank(
        &self,
        inputs: &AssessmentInputs,
        class: &ClassId,
        student: &StudentId,
        sections: &mut [Section],
    ) {
        let Some(policy) = self.policy.as_ref() else {
            return;
        };
        let offers = self.offers.iter().map(|o| &o.id).collect::<HashSet<_>>();
        // Join in mark order, even when assessment IDs and mark IDs sort differently.
        let by_sheet = inputs
            .periods
            .iter()
            .flat_map(|p| &p.sheets)
            .filter(|s| {
                s.class_group_id == *class
                    && s.marks_status == Stage::Submitted
                    && offers.contains(&s.class_subject_id)
            })
            .map(|sheet| {
                let roster = sheet
                    .marks_review
                    .roster_student_ids
                    .iter()
                    .collect::<HashSet<_>>();
                (sheet.id.as_str(), (sheet, roster))
            })
            .collect::<HashMap<_, _>>();
        let mut by_offer = HashMap::new();
        for mark in &inputs.marks {
            #[cfg(feature = "query-cost")]
            {
                grades::profile::join();
                grades::profile::sheet();
            }
            if let Some((sheet, roster)) = by_sheet.get(mark.assessment_id.as_str())
                && roster.contains(&mark.student_id)
            {
                by_offer
                    .entry(&sheet.class_subject_id)
                    .or_insert_with(HashMap::new)
                    .entry(&mark.student_id)
                    .or_insert_with(Vec::new)
                    .push((*sheet, mark));
            }
        }
        drop(by_sheet);
        Section::visit(sections, &mut |s| {
            let Some(groups) = s.class_subject_id.as_ref().and_then(|id| by_offer.get(id)) else {
                return;
            };
            let values = groups
                .iter()
                .filter_map(|(id, pairs)| {
                    grades::average(pairs, Some(policy))
                        .map(|v| (id.to_string(), grades::round(v, Some(&policy.scale))))
                })
                .collect::<Vec<_>>();
            if values
                .iter()
                .any(|(id, v)| id == student.as_str() && Some(*v) == s.average)
            {
                (s.rank, s.participant_count) = grades::competition(values)
                    .get(student.as_str())
                    .copied()
                    .unzip()
            }
        });
    }
}
pub(crate) fn annual_rank(
    rows: Vec<Report>,
    student: &StudentId,
    a: &Aggregation,
    policy: Option<&GradingPolicy>,
    sections: &mut [Section],
) {
    let mut members = std::collections::HashMap::new();
    for row in rows {
        members
            .entry(row.student_id.clone())
            .or_insert_with(Vec::new)
            .push(row)
    }
    Section::visit(sections, &mut |s| {
        let Some(subject) = &s.subject_id else { return };
        let values = members
            .iter()
            .filter_map(|(id, prior)| {
                a.subject_average(prior, subject)
                    .map(|v| (id.to_string(), grades::round(v, policy.map(|p| &p.scale))))
            })
            .collect::<Vec<_>>();
        if values
            .iter()
            .any(|(id, value)| id == student.as_str() && Some(*value) == s.average)
        {
            (s.rank, s.participant_count) = grades::competition(values)
                .get(student.as_str())
                .copied()
                .unzip()
        }
    });
}
