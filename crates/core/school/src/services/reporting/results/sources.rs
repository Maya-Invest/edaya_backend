use super::*;

pub struct Sources {
    pub periods: Vec<Period>,
    pub published: Vec<Period>,
    pub prior: Vec<Report>,
    pub ready: bool,
    pub aggregation: Option<Aggregation>,
}
impl Sources {
    pub fn load(
        repo: &impl Results,
        student: &StudentId,
        target: &Period,
        aggregation: Option<Aggregation>,
        revision: Option<u32>,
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
        let all = repo.periods()?;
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
    pub fn reports(&self) -> Option<&Aggregation> {
        self.aggregation
            .as_ref()
            .filter(|a| a.source == "report_cards")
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
        let mut periods = self.periods.iter();
        let mut data =
            EvaluationSet::load(repo, student, class, periods.next().ok_or(Error::Storage)?)?;
        for p in periods {
            let other = EvaluationSet::load(repo, student, class, p)?;
            data.rows.extend(other.rows);
            data.marks.extend(other.marks);
            for o in other.offers {
                if !data.offers.iter().any(|r| r.id == o.id) {
                    data.offers.push(o)
                }
            }
        }
        Ok(data)
    }
}
