use super::*;
use crate::domain::academics::catalog;
pub(super) fn validate(repo: &impl Finance, fee: &Service) -> Result<()> {
    if let Automatic::Matching {
        grade_level_ids,
        placement_status_ids,
    } = &fee.auto_billing
    {
        let grades = repo.grades()?;
        let statuses = repo.status_options()?;
        if grade_level_ids.as_ref().is_some_and(|ids| {
            ids.is_empty() || ids.iter().any(|id| !grades.iter().any(|g| &g.id == id))
        }) {
            return Err(fail(
                "AUTO_BILLING_GRADE_INVALID",
                "Select a grade level in this school",
            ));
        }
        if placement_status_ids.as_ref().is_some_and(|ids| {
            ids.is_empty() || ids.iter().any(|id| !statuses.iter().any(|s| &s.id == id))
        }) {
            return Err(fail(
                "AUTO_BILLING_STATUS_INVALID",
                "Select a placement status in this school",
            ));
        }
    }
    Ok(())
}
pub(super) fn schedule(
    repo: &impl Finance,
    fee: &Service,
    by: &ActorId,
    trigger: &str,
    student: Option<StudentId>,
    at: Instant,
) -> Result<()> {
    if fee.status != "active" || fee.auto_billing == Automatic::Off {
        return Ok(());
    }
    repo.save_run(&Run {
        id: repo.generate_id(),
        catalog_service_id: fee.id.clone(),
        academic_year_id: fee.academic_year_id.clone(),
        student_id: student,
        trigger: trigger.into(),
        triggered_by_id: by.clone(),
        configuration_revision: repo.fee_revision(fee)?,
        status: "pending".into(),
        cursor: String::new(),
        created_count: 0,
        skipped_count: 0,
        failure_code: None,
        created_at: at,
        updated_at: at,
    })
}
pub fn student_changed(
    repo: &impl Finance,
    a: &Actor,
    student: &StudentId,
    year: &YearId,
    trigger: &str,
    at: Instant,
) -> Result<()> {
    for f in repo.catalog(std::slice::from_ref(year))? {
        schedule(
            repo,
            &f,
            &a.profile().actor_id,
            trigger,
            Some(student.clone()),
            at,
        )?
    }
    Ok(())
}
fn read(a: &Actor) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    if [READ, MANAGE, "FINANCIAL_CONFIG_READ"]
        .iter()
        .any(|p| a.school_grant(p))
    {
        Ok(())
    } else {
        Err(Error::Forbidden)
    }
}
pub struct Options {
    pub automatic: bool,
    pub grades: Vec<catalog::Grade>,
    pub statuses: Vec<StatusOption>,
}
pub fn options(repo: &impl Finance, a: &Actor) -> Result<Options> {
    read(a)?;
    Ok(Options {
        automatic: a.auto_billing(None),
        grades: repo.grades()?,
        statuses: repo.status_options()?,
    })
}
pub fn runs(repo: &impl Finance, a: &Actor, id: &str) -> Result<Vec<Run>> {
    read(a)?;
    get(repo, id)?;
    repo.fee_runs(id)
}
pub fn authorized_retry_run(repo: &impl Finance, a: &Actor, q: &Retry) -> Result<Run> {
    let r = repo.run_by_id(&q.run_id)?.ok_or(Error::Forbidden)?;
    if !a.auto_billing(Some(&r.academic_year_id)) {
        return Err(Error::Forbidden);
    }
    Ok(r)
}
pub fn retry(repo: &impl Finance, a: &Actor, q: Retry, at: Instant) -> Result<String> {
    let mut r = authorized_retry_run(repo, a, &q)?;
    required_request(&q.request_id)?;
    let cmd = Command::Retry(&q);
    if repo.prior_finance(a.profile(), cmd)?.is_none() {
        if r.status != "failed" {
            return Err(fail(
                "AUTO_BILLING_NOT_FAILED",
                "Only failed billing runs can be retried",
            ));
        }
        r.status = "pending".into();
        r.failure_code = None;
        r.updated_at = at;
        repo.save_run(&r)?;
        finish(repo, a, cmd, &r.id, at)?;
    }
    Ok(r.id)
}
/// A batch commits its cursor, charges and enrollment records together.
pub fn advance(repo: &impl Finance, at: Instant) -> Result<bool> {
    let Some(mut r) = repo.next_run()? else {
        return Ok(false);
    };
    let fee = get(repo, &r.catalog_service_id)?;
    if fee.academic_year_id != r.academic_year_id {
        return Err(Error::Forbidden);
    }
    agreement(&currency(repo)?, &fee.currency)?;
    let students = if fee.status == "active" && fee.auto_billing != Automatic::Off {
        repo.billing_students(&r)?
    } else {
        vec![]
    };
    let more = students.len() == 25 && r.student_id.is_none();
    for (student, grade, status) in students {
        r.cursor = student.to_string();
        let eligible = match &fee.auto_billing {
            Automatic::Off => false,
            Automatic::All => true,
            Automatic::Matching {
                grade_level_ids,
                placement_status_ids,
            } => {
                grade_level_ids
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&grade))
                    && placement_status_ids
                        .as_ref()
                        .is_none_or(|ids| status.as_ref().is_some_and(|s| ids.contains(s)))
            }
        };
        if !eligible || !repo.assignments_for_fee(&fee.id, &student)?.is_empty() {
            r.skipped_count += 1;
            continue;
        }
        let details = Automation {
            run_id: r.id.clone(),
            trigger: r.trigger.clone(),
            triggered_by_id: r.triggered_by_id.to_string(),
            configuration_revision: repo.fee_revision(&fee)?,
        };
        let row = fee.enroll(
            repo.automatic_id(&fee, &student)?,
            student,
            None,
            Some(details),
            at,
        )?;
        repo.save_subscription(&row)?;
        repo.save_charge(&row.charge(None, at)?)?;
        r.created_count += 1;
    }
    if r.student_id.is_some()
        && r.cursor.is_empty()
        && fee.status == "active"
        && fee.auto_billing != Automatic::Off
    {
        r.skipped_count += 1
    }
    r.status = if more { "running" } else { "completed" }.into();
    r.updated_at = at;
    repo.save_run(&r)?;
    Ok(more || repo.next_run()?.is_some())
}
/// Called in a separate transaction only after the failed page rolled back.
pub fn mark_failed(repo: &impl Finance, id: &str, at: Instant) -> Result<()> {
    if let Some(mut r) = repo.run_by_id(id)?
        && matches!(r.status.as_str(), "pending" | "running")
    {
        r.status = "failed".into();
        r.failure_code = Some("AUTO_BILLING_FAILED".into());
        r.updated_at = at;
        repo.save_run(&r)?;
    }
    Ok(())
}
