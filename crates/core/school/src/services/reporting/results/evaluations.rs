use super::*;
use crate::domain::academics::{catalog::Grade, teaching::Program};
use std::collections::{HashMap, HashSet};

impl EvaluationSet {
    pub fn load(
        repo: &impl Results,
        student: &StudentId,
        class: &Class,
        period: &Period,
    ) -> Result<Self> {
        Ok(load(
            repo,
            student,
            class,
            std::slice::from_ref(period),
            None,
            None,
        )?
        .0)
    }
}

fn program(repo: &impl Results, class: &Class) -> Result<Program> {
    let year = &class.academic_year_id;
    let mut program = repo.program(Some(year))?;
    program.subjects.retain(|s| {
        s.grade_level_id == class.grade_level_id
            && s.academic_year_id == *year
            && s.school_id == class.school_id
    });
    program.subjects.sort_by(|a, b| {
        a.report_order
            .cmp(&b.report_order)
            .then(a.name.cmp(&b.name))
            .then(a.id.as_str().cmp(b.id.as_str()))
    });
    let subjects = program
        .subjects
        .iter()
        .map(|s| &s.id)
        .collect::<HashSet<_>>();
    program
        .offerings
        .retain(|o| subjects.contains(&o.subject_id));
    Ok(program)
}

// One student's placements, one grade and policy revision, one transaction.
// Keep the full cohort local to this calculation. Only the child's contributions
// belong in the returned family result or a generated report.
pub(super) fn load(
    repo: &impl Results,
    student: &StudentId,
    class: &Class,
    periods: &[Period],
    history: Option<&[Enrollment]>,
    level: Option<&Grade>,
) -> Result<(EvaluationSet, AssessmentInputs)> {
    if periods.is_empty() {
        return Err(Error::Storage);
    }
    let school = repo.school_info()?;
    let year = &class.academic_year_id;
    if class.school_id != school.id
        || periods
            .iter()
            .any(|p| p.school_id != school.id || p.academic_year_id != *year)
    {
        return Err(Error::Forbidden);
    }
    let windows = periods
        .iter()
        .map(|p| {
            Ok((
                day_start(p.start_date, &school.time_zone, false)?,
                day_start(p.end_date, &school.time_zone, true)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let loaded;
    let history = match history {
        Some(history) => history,
        None => {
            loaded = repo.history(student)?;
            &loaded
        }
    };
    let mut selections = vec![];
    let mut classes = vec![];
    for entry in history.iter().filter(|e| e.academic_year_id == *year) {
        selections.extend(repo.selections(&entry.id)?);
        classes.push(entry.class_group_id.clone());
    }
    let program = program(repo, class)?;
    let offers = program
        .offerings
        .iter()
        .map(|o| &o.id)
        .collect::<HashSet<_>>();
    let mut by_period = periods
        .iter()
        .map(|p| (p.id.as_str(), Vec::new()))
        .collect::<HashMap<_, _>>();
    let mut ids = vec![];
    for sheet in repo.evaluations(&classes)? {
        if let Some(bucket) = by_period.get_mut(sheet.period_id.as_str())
            && offers.contains(&sheet.class_subject_id)
        {
            ids.push(sheet.id.clone());
            bucket.push(sheet);
        }
    }
    let marks = repo.assessment_results(&ids)?;
    let indexed = grades::MarksBySheet::new(&marks);
    let mut groups = Vec::with_capacity(periods.len());
    for (period, (begin, end)) in periods.iter().zip(windows) {
        let mut chosen = selections
            .iter()
            .filter(|s| s.overlaps_until(begin, end))
            .map(|s| s.class_subject_id.clone())
            .collect::<HashSet<_>>();
        let mut sheets = vec![];
        for sheet in by_period.remove(period.id.as_str()).ok_or(Error::Storage)? {
            if sheet.marks_status == Stage::Draft {
                let mark = indexed.mark(&sheet, student);
                if mark.is_some_and(|m| m.score.is_some()) {
                    chosen.insert(sheet.class_subject_id.clone());
                }
                let when = sheet.due_at.or(sheet.starts_at).or(sheet
                    .lesson_session_id
                    .as_ref()
                    .map(|id| repo.lesson(id).map(|l| l.starts_at))
                    .transpose()?);
                if mark.is_none() {
                    let Some(when) = when else { continue };
                    if !repo
                        .participants(&sheet.class_group_id, when, Some(&sheet.class_subject_id))?
                        .contains(student)
                    {
                        continue;
                    }
                }
            }
            sheets.push(sheet);
        }
        groups.push(PeriodSheets { chosen, sheets });
    }
    let policy = match level {
        Some(level) => level.policy(year).cloned(),
        None => repo
            .grades()?
            .into_iter()
            .find(|g| g.id == class.grade_level_id && g.school_id == class.school_id)
            .and_then(|g| g.policy(year).cloned()),
    };
    let modules = repo.modules(&class.grade_level_id, year)?;
    let data = EvaluationSet::calculate(student, program, policy, modules, &groups, &indexed)?;
    Ok((
        data,
        AssessmentInputs {
            periods: groups,
            marks,
        },
    ))
}
