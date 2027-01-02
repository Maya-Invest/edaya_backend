use super::*;
use std::collections::HashSet;

pub fn group_at_end(repo: &impl Results, student: &StudentId, period: &Period) -> Result<Class> {
    class_at_end(repo, &repo.history(student)?, period)
}

pub(super) fn class_at_end(
    repo: &impl Results,
    history: &[Enrollment],
    period: &Period,
) -> Result<Class> {
    let mut candidates = history.iter().filter(|e| {
        e.academic_year_id == period.academic_year_id
            && e.enrolled_at <= period.end_date
            && e.ended_at().is_none_or(|end| end > period.end_date)
    });
    let Some(e) = candidates.next().filter(|_| candidates.next().is_none()) else {
        return Err(grades::conflict(
            "REPORT_CARD_ENROLLMENT_AMBIGUOUS",
            "Exactly one enrollment must be effective at the end of the report period",
        ));
    };
    repo.class(&e.class_group_id)
}

impl Sources {
    pub fn load(
        repo: &impl Results,
        student: &StudentId,
        target: &Period,
        aggregation: Option<Aggregation>,
        revision: Option<u32>,
    ) -> Result<Self> {
        Self::from_periods(repo, student, target, aggregation, revision, || {
            repo.periods()
        })
    }

    pub(super) fn from_periods(
        repo: &impl Results,
        student: &StudentId,
        target: &Period,
        aggregation: Option<Aggregation>,
        revision: Option<u32>,
        catalog: impl FnOnce() -> Result<Vec<Period>>,
    ) -> Result<Self> {
        let Some(input) = aggregation else {
            return Ok(Self {
                periods: vec![target.clone()],
                published: vec![target.clone()],
                prior: vec![],
                ready: true,
                aggregation: None,
            });
        };
        if input.source_period_ids.is_empty()
            || !matches!(input.source.as_str(), "report_cards" | "assessments")
            || input
                .period_weights_by_period_id
                .as_ref()
                .is_some_and(|w| w.values().any(|v| *v <= 0.))
        {
            return Err(Error::Invalid("Invalid aggregation source or weighting"));
        }
        let all = catalog()?;
        let mut seen = HashSet::new();
        let mut periods = vec![];
        let mut prior = vec![];
        let mut published = vec![];
        let mut ready = true;
        for id in &input.source_period_ids {
            if !seen.insert(id) || *id == target.id {
                return Err(grades::conflict(
                    "AGGREGATED_REPORT_CARD_PERIODS_INVALID",
                    "Contributing periods must be distinct and exclude the target",
                ));
            }
            let p = all
                .iter()
                .find(|p| {
                    p.id == *id
                        && p.academic_year_id == target.academic_year_id
                        && p.school_id == target.school_id
                })
                .ok_or_else(|| {
                    grades::conflict(
                        "AGGREGATED_REPORT_CARD_PERIODS_INVALID",
                        "Contributing periods must belong to the same school and academic year",
                    )
                })?;
            periods.push(p.clone());
            if p.is_published {
                published.push(p.clone())
            } else {
                ready = false
            }
            if input.source == "report_cards" {
                let Some(row) = repo
                    .reports_for(student, id)?
                    .pop()
                    .filter(Report::published)
                else {
                    ready = false;
                    continue;
                };
                ready &= row.revised_draft.is_none()
                    && !row.calculation_stale
                    && row.pending_assessment_ids.is_empty()
                    && row.pending_correction_ids.is_empty();
                if revision.is_some()
                    && row
                        .revised_draft
                        .as_ref()
                        .is_some_and(|r| r.grading_policy_revision == revision)
                {
                    prior.push(row.current().snapshot())
                } else {
                    prior.push(row)
                }
            }
        }
        Ok(Self {
            periods,
            published,
            prior,
            ready,
            aggregation: Some(input),
        })
    }
    pub fn capture(&self, repo: &impl Results) -> Result<Option<Aggregation>> {
        let mut config = self.aggregation.clone();
        if let Some(a) = &mut config {
            a.source_report_versions = if a.source == "report_cards" {
                Some(
                    self.prior
                        .iter()
                        .map(|r| {
                            Ok(SourceReport {
                                period_id: r.period_id.clone(),
                                result_id: r.id.clone(),
                                version: r.version,
                                source_version: repo.academic_version(r)?,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?,
                )
            } else {
                None
            }
        }
        Ok(config)
    }
    pub fn evaluations(
        &self,
        repo: &impl Results,
        student: &StudentId,
        class: &Class,
    ) -> Result<EvaluationSet> {
        Ok(evaluations::load(repo, student, class, &self.periods, None, None)?.0)
    }

    pub(in crate::services::reporting) fn for_grade(
        &self,
        repo: &impl Results,
        student: &StudentId,
        class: &Class,
        level: &crate::domain::academics::catalog::Grade,
    ) -> Result<EvaluationSet> {
        Ok(evaluations::load(repo, student, class, &self.periods, None, Some(level))?.0)
    }
}
