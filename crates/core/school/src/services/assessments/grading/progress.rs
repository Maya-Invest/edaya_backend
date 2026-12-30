use super::*;

pub fn advance(repo: &impl Grading, now: Instant) -> Result<bool> {
    const LIMIT: usize = 50;
    for mut level in repo.grades()? {
        let Some(index) = level.grading_policies.iter().position(|p| {
            p.work_id.is_some()
                && p.status.as_deref() == Some("updating")
                && level
                    .policy(&p.academic_year_id)
                    .is_some_and(|fresh| p.revision == fresh.revision)
        }) else {
            continue;
        };
        let policy = &mut level.grading_policies[index];
        let year = &policy.academic_year_id;
        if !repo.school_years()?.iter().any(|y| {
            y.id == *year
                && y.school_id == level.school_id
                && y.status == "published"
                && now >= y.start_date
                && now <= y.end_date
        }) {
            policy.status = Some("failed".into());
            policy.failure_code = Some("GRADING_UPDATE_FAILED".into());
            repo.update_grade(&level)?;
            return Ok(true);
        }
        let mut cursor = policy
            .cursor
            .clone()
            .unwrap_or_else(|| ProgressCursor::phase("marks"));
        match cursor.phase.as_str() {
            "marks" => {
                let page = repo.marks_page(&level.id, year, &cursor.after_id, LIMIT)?;
                let size = page.len();
                for (mut mark, maximum) in page {
                    if mark.original_entry.is_none() {
                        mark.original_entry = mark.score.map(|value| Entry {
                            kind: "numeric".into(),
                            value,
                            maximum,
                        });
                    }
                    mark.calculation = mark
                        .original_entry
                        .as_ref()
                        .filter(|_| {
                            !matches!(
                                mark.designation,
                                Some(
                                    assessments::Designation::Absent
                                        | assessments::Designation::Exempt
                                )
                            )
                        })
                        .map(|entry| {
                            Calculation::describe(
                                entry.value / entry.maximum * policy.scale.max_score,
                                policy,
                            )
                        })
                        .transpose()?;
                    repo.store_result(&mark)?;
                    cursor.after_id = mark.id
                }
                if size < LIMIT {
                    cursor = ProgressCursor::phase("reports")
                }
            }
            "reports" | "annual" => {
                let annual = cursor.phase == "annual";
                let batch = repo.pending_reports(&level.id, year, policy.revision, annual)?;
                let full = batch.len() == 5;
                for report in batch {
                    let p = repo
                        .periods()?
                        .into_iter()
                        .find(|p| {
                            p.id == report.period_id
                                && p.school_id == level.school_id
                                && p.academic_year_id == *year
                        })
                        .ok_or(Error::Storage)?;
                    let draft = report.current();
                    let class = repo.class(&draft.class_group_id)?;
                    let input = results::Generate {
                        id: report.id.clone(),
                        period_id: p.id.clone(),
                        student_id: report.student_id.clone(),
                        generated_at: None,
                        aggregation: draft.aggregation.clone(),
                    };
                    let built = crate::services::reporting::reports::build(
                        repo,
                        input,
                        &class,
                        &p,
                        Some(report),
                        now,
                        true,
                    );
                    match built {
                        Ok(row) => {
                            cursor.after_id = row.id.clone();
                            repo.store_report(&row)?
                        }
                        Err(Error::Storage) => return Err(Error::Storage),
                        Err(_) => {
                            policy.status = Some("failed".into());
                            policy.failure_code = Some("GRADING_UPDATE_FAILED".into());
                            repo.update_grade(&level)?;
                            return Ok(true);
                        }
                    }
                }
                if !full {
                    cursor = ProgressCursor::phase(if annual { "rankings" } else { "annual" })
                }
            }
            "rankings" => {
                if !repo
                    .pending_reports(&level.id, year, policy.revision, false)?
                    .is_empty()
                    || !repo
                        .pending_reports(&level.id, year, policy.revision, true)?
                        .is_empty()
                {
                    cursor = ProgressCursor::phase("reports")
                } else {
                    let mut classes = repo
                        .classes()?
                        .into_iter()
                        .filter(|c| {
                            c.academic_year_id == *year
                                && c.school_id == level.school_id
                                && c.grade_level_id == level.id
                                && c.id.as_str() > cursor.class_id.as_str()
                        })
                        .collect::<Vec<_>>();
                    classes.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
                    if let Some(class) = classes.first() {
                        let mut groups = HashMap::new();
                        for r in repo.ranking_rows(&class.id, None)? {
                            let snapshot = r.current();
                            if snapshot.grading_policy_revision == Some(policy.revision) {
                                groups
                                    .entry((
                                        snapshot.period_id.clone(),
                                        snapshot.report_configuration_revision,
                                    ))
                                    .or_insert_with(Vec::new)
                                    .push(r);
                            }
                        }
                        for cohort in groups.values_mut() {
                            let original = cohort.clone();
                            results::rank_cohort(cohort)?;
                            for (a, b) in original.iter().zip(cohort) {
                                if a != b {
                                    repo.store_report(b)?;
                                }
                            }
                        }
                        cursor.class_id = class.id.to_string()
                    }
                    if classes.len() <= 1 {
                        cursor = ProgressCursor::phase("done")
                    }
                }
            }
            _ => return Err(Error::Storage),
        }
        let done = cursor.phase == "done";
        policy.cursor = Some(cursor);
        policy.work_id = (!done).then(|| repo.generate_id());
        policy.status = Some(if done { "completed" } else { "updating" }.into());
        repo.update_grade(&level)?;
        return Ok(true);
    }
    Ok(false)
}
