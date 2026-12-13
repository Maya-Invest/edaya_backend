use super::*;
use crate::domain::{
    academics::{catalog::Period, teaching::Program},
    reporting::results::{Aggregation, Report, Section},
};
use std::collections::{BTreeMap, HashSet};

fn current(r: &Report) -> Result<()> {
    if !r.published() {
        return Err(unpublished());
    }
    if r.calculation_stale
        || !r.pending_assessment_ids.is_empty()
        || !r.pending_correction_ids.is_empty()
    {
        return Err(stale());
    }
    Ok(())
}
fn stale() -> Error {
    conflict(
        "DOCUMENT_SOURCE_CHANGED",
        "Regenerate the annual result from the published contributing reports",
    )
}
fn weight<'a>(config: &'a Aggregation, key: &str) -> Option<&'a f64> {
    config
        .period_weights_by_period_id
        .as_ref()
        .and_then(|weights| weights.get(key))
}
pub(super) fn comparable(annual: &Report, peer: &Report) -> bool {
    let (Some(a), Some(b)) = (&annual.aggregation, &peer.aggregation) else {
        return false;
    };
    current(peer).is_ok()
        && a.source == b.source
        && a.source_period_ids.len() == b.source_period_ids.len()
        && a.source_period_ids.iter().all(|id| {
            b.source_period_ids.contains(id)
                && weight(a, id).unwrap_or(&1.) == weight(b, id).unwrap_or(&1.)
        })
}

pub(super) fn permitted(
    repo: &impl Documents,
    actor: &Actor,
    projection: &Projection,
    facts: &Facts,
    issue: bool,
) -> Result<bool> {
    let annual = facts
        .report
        .as_ref()
        .and_then(|v| v.annual.as_ref())
        .ok_or(Error::Storage)?;
    for entry in &annual.periods {
        let class = repo.class(&entry.result.class_group_id)?;
        if !actor.document(projection, Some(&class), issue) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn resolve_subjects(
    row: &Report,
    program: &Program,
    subjects: &mut BTreeMap<String, AcademicSubjectId>,
) -> Result<()> {
    let mut seen = HashSet::new();
    for s in Section::flat(&row.section_results)
        .into_iter()
        .filter(|s| s.section_kind == "subject")
    {
        let mut id = s.subject_id.clone();
        if let Some(key) = &s.class_subject_id {
            let o = program
                .offerings
                .iter()
                .find(|o| o.id == *key && o.class_group_id == row.class_group_id)
                .ok_or(Error::Forbidden)?;
            subjects.insert(o.id.to_string(), o.subject_id.clone());
            id.get_or_insert_with(|| o.subject_id.clone());
        }
        if !seen.insert(id.ok_or_else(missing)?) {
            return Err(changed());
        }
    }
    Ok(())
}

// Resolve exactly the publication captured by the annual calculation. A later
// republication of a term must not silently replace marks on the annual PDF.
pub(super) fn collect(
    repo: &impl Documents,
    r: &Report,
    p: &Period,
    program: &Program,
) -> Result<Annual> {
    current(r)?;
    let config = r
        .aggregation
        .as_ref()
        .filter(|a| a.source == "report_cards")
        .ok_or_else(missing)?;
    let periods = repo.periods()?;
    let mut slots = vec![];
    let mut subjects = BTreeMap::new();
    resolve_subjects(r, program, &mut subjects)?;
    for id in &config.source_period_ids {
        let period = periods
            .iter()
            .find(|v| {
                v.id == *id
                    && v.school_id == p.school_id
                    && v.academic_year_id == p.academic_year_id
            })
            .ok_or_else(changed)?;
        if !period.is_published {
            return Err(unpublished());
        }
        if period.id == p.id || period.start_date < p.start_date || period.end_date > p.end_date {
            return Err(changed());
        }
        slots.push(period);
    }
    slots.sort_by_key(|v| v.start_date);
    if slots.is_empty()
        || slots
            .windows(2)
            .any(|pair| pair[0].end_date >= pair[1].start_date)
    {
        return Err(changed());
    }
    let mut prior = vec![];
    for period in slots {
        let mut rows = repo.reports_for(&r.student_id, &period.id)?;
        rows.retain(Report::published);
        if rows.len() != 1 {
            return Err(unpublished());
        }
        let latest = rows.pop().ok_or_else(unpublished)?;
        let expected = config
            .source_report_versions
            .iter()
            .flatten()
            .find(|entry| entry.period_id == period.id && entry.result_id == latest.id)
            .ok_or_else(stale)?;
        let mut snapshot = None;
        for candidate in std::iter::once(&latest).chain(&latest.publication_history) {
            if repo.academic_version(candidate)? == expected.source_version {
                snapshot = Some(candidate.snapshot());
                break;
            }
        }
        let result = snapshot.ok_or_else(stale)?;
        current(&result)?;
        if result.student_id != r.student_id
            || result.period_id != period.id
            || result.academic_year_id != p.academic_year_id
            || result.aggregation.is_some()
            || result.grading.as_ref().map(|g| (&g.scale_id, g.maximum))
                != r.grading.as_ref().map(|g| (&g.scale_id, g.maximum))
        {
            return Err(changed());
        }
        resolve_subjects(&result, program, &mut subjects)?;
        prior.push(Contributor {
            period: SourcePeriod {
                id: period.id.clone(),
                name: period.name.clone(),
                start_date: period.start_date,
            },
            result,
        });
    }
    Ok(Annual {
        subjects,
        periods: prior,
    })
}
