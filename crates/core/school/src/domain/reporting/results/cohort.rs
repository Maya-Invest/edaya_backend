use super::*;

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
