use super::*;

pub fn family(
    repo: &impl Results,
    actor: &Actor,
    student: &StudentId,
    id: &str,
) -> Result<PeriodResults> {
    actor.require_child(student)?;
    let periods = repo.periods()?;
    let period = periods
        .iter()
        .find(|p| {
            p.id == id
                && p.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == p.academic_year_id)
        })
        .cloned()
        .ok_or(Error::Forbidden)?;
    let history = repo.history(student)?;
    if !history
        .iter()
        .any(|e| e.academic_year_id == period.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    let configured = repo.reports_for(student, id)?.pop();
    let aggregation = configured.as_ref().and_then(|r| r.aggregation.clone());
    let report = configured
        .filter(Report::published)
        .map(|r| repo.visible_report(r))
        .transpose()?;
    let class = match &report {
        Some(r) => repo.class(&r.class_group_id)?,
        None => sources::class_at_end(repo, &history, &period)?,
    };
    if class.academic_year_id != period.academic_year_id {
        return Err(grades::conflict(
            "REPORT_PERIOD_SCOPE_INVALID",
            "The placement must belong to the requested year",
        ));
    }
    let sources = Sources::from_periods(repo, student, &period, aggregation, None, || Ok(periods))?;
    let (data, inputs) = evaluations::load(
        repo,
        student,
        &class,
        &sources.periods,
        Some(&history),
        None,
    )?;
    let ready = report.is_some()
        || data.ready()
            && sources.ready
            && sources
                .prior
                .iter()
                .all(|r| r.grading_policy_revision == data.policy.as_ref().map(|p| p.revision));
    let (sections, average, grading) = if let Some(r) = &report {
        (
            r.section_results.clone(),
            r.overall_average,
            r.grading.clone(),
        )
    } else {
        let mut sections = data.sections(&class.id, ready, &sources)?;
        if ready {
            if let Some(a) = sources.reports() {
                annual_rank(
                    repo.results_in_class(&class.id, &a.source_period_ids)?,
                    student,
                    a,
                    data.policy.as_ref(),
                    &mut sections,
                );
            } else {
                data.live_rank(&inputs, &class.id, student, &mut sections);
            }
        }
        let (_, average) = Section::weighted(&sections);
        let grading = average
            .zip(data.policy.as_ref())
            .map(|(v, p)| Calculation::describe(v, p))
            .transpose()?;
        (sections, average, grading)
    };
    Ok(PeriodResults {
        class,
        period,
        report,
        ready,
        sections,
        average,
        grading,
        marks: data.marks,
    })
}

pub fn subject_marks(
    repo: &impl Results,
    actor: &Actor,
    q: &SubjectQuery,
) -> Result<PeriodResults> {
    let mut data = family(repo, actor, &q.student_id, &q.period_id)?;
    data.select_subject(&q.subject_id);
    Ok(data)
}
