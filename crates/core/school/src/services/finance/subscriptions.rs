use super::*;

pub fn edit(
    repo: &impl Finance,
    a: &Actor,
    verb: Action,
    q: ServiceEdit,
    at: Instant,
) -> Result<Service> {
    a.require_staff(&a.profile().school_id)?;
    if !a.school_grant(MANAGE) {
        return Err(Error::Forbidden);
    }
    if verb != Action::Create {
        required_request(q.request_id.as_deref().unwrap_or_default())?
    }
    let cmd = Command::Service(verb, &q);
    let mut row = if verb == Action::Create {
        Service::create(a.profile().school_id.clone(), &q, at)?
    } else {
        get(repo, &q.id)?
    };
    if !repo.has_year(&row.academic_year_id)? {
        return Err(Error::Forbidden);
    }
    if (q.auto_billing.is_some() || row.auto_billing != Automatic::Off)
        && !a.auto_billing(Some(&row.academic_year_id))
    {
        return Err(Error::Forbidden);
    }
    if let Some(Outcome::Id(id)) = repo.prior_finance(a.profile(), cmd)? {
        return get(repo, &id);
    }
    if verb == Action::Create {
        if repo.service(&row.id)?.is_some() {
            return Err(fail(
                "COMMAND_REPLAY_CONFLICT",
                "Catalog service already exists",
            ));
        }
    } else {
        row.change(verb, &q, at)?
    }
    agreement(&currency(repo)?, &row.currency)?;
    billing::validate(repo, &row)?;
    repo.save_service(&row)?;
    billing::schedule(repo, &row, &a.profile().actor_id, "fee_saved", None, at)?;
    finish(repo, a, cmd, &row.id, at)?;
    Ok(row)
}
pub fn enroll(repo: &impl Finance, a: &Actor, q: Enroll, at: Instant) -> Result<Vec<Subscription>> {
    if !(1..=100).contains(&q.student_ids.len()) {
        return Err(fail(
            "ENROLLMENT_BATCH_LIMIT",
            "Enrollment batch must contain 1–100 students",
        ));
    }
    let fee = get(repo, &q.catalog_service_id)?;
    if fee.status != "active" {
        return Err(fail(
            "CATALOG_INACTIVE",
            format!("Catalog service {} is not active", fee.id),
        ));
    }
    agreement(&currency(repo)?, &fee.currency)?;
    let mut unique = q.student_ids.clone();
    unique.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    unique.dedup();
    for s in &unique {
        access(repo, a, RECORD, s, &fee.academic_year_id)?
    }
    let cmd = Command::Enroll(&q);
    if let Some(Outcome::Ids(ids)) = repo.prior_finance(a.profile(), cmd)? {
        return ids.iter().map(|id| subscription(repo, id)).collect();
    }
    let mut result = Vec::new();
    let mut ids = Vec::new();
    let key = clean(&q.id)?;
    for s in &unique {
        let id = if unique.len() == 1 {
            key.clone()
        } else {
            format!("{key}:{s}")
        };
        if repo.subscription(&id)?.is_some() {
            return Err(fail(
                "COMMAND_REPLAY_CONFLICT",
                "Service enrollment already exists",
            ));
        }
        if repo
            .assignments_for_fee(&fee.id, s)?
            .iter()
            .any(|v| v.status == "active")
        {
            return Err(fail(
                "ENROLLMENT_ACTIVE_EXISTS",
                format!("Student {s} is already enrolled in {}", fee.id),
            ));
        }
        let row = fee.enroll(id.clone(), s.clone(), q.price_override, None, at)?;
        repo.save_subscription(&row)?;
        repo.save_charge(&row.charge(q.due_date, at)?)?;
        ids.push(id);
        result.push(row);
    }
    repo.commit_finance(a.profile(), cmd, &Outcome::Ids(ids), &q.id, at)?;
    Ok(result)
}
pub fn materialize(repo: &impl Finance, a: &Actor, id: &str, at: Instant) -> Result<Charge> {
    let row = subscription(repo, id)?;
    access(repo, a, RECORD, &row.student_id, &row.academic_year_id)?;
    if let Some(c) = repo.charge(id)? {
        return Ok(c);
    }
    let c = row.charge(None, at)?;
    repo.save_charge(&c)?;
    Ok(c)
}
pub fn withdraw(repo: &impl Finance, a: &Actor, q: Withdraw, at: Instant) -> Result<Subscription> {
    let mut row = subscription(repo, &q.enrollment_id)?;
    access(repo, a, CANCEL, &row.student_id, &row.academic_year_id)?;
    let cmd = Command::Withdraw(&q);
    if repo.prior_finance(a.profile(), cmd)?.is_none() {
        if row.status == "active" {
            if repo
                .charge(&row.id)?
                .is_some_and(|c| c.cancelled_at.is_none())
            {
                return Err(fail(
                    "ENROLLMENT_HAS_CHARGE",
                    format!("Enrollment {} still has an active charge", row.id),
                ));
            }
            row.status = "cancelled".into();
            row.cancellation_reason = Some(clean(&q.reason)?);
            row.cancelled_at = Some(at);
            row.cancelled_by_id = Some(a.profile().actor_id.clone());
            row.updated_at = Some(at);
            repo.save_subscription(&row)?;
        }
        finish(repo, a, cmd, &row.id, at)?;
    }
    Ok(row)
}
pub fn reduce(
    repo: &impl Finance,
    a: &Actor,
    verb: Change,
    q: Reduction,
    at: Instant,
) -> Result<Charge> {
    let mut c = charge(repo, &q.charge_id)?;
    required_request(&q.request_id)?;
    access(repo, a, RECORD, &c.student_id, &c.academic_year_id)?;
    if verb == Change::Cancel {
        access(repo, a, CANCEL, &c.student_id, &c.academic_year_id)?
    }
    let cmd = Command::Reduction(verb, &q);
    if repo.prior_finance(a.profile(), cmd)?.is_none() {
        c.reduce(verb, &q, &a.profile().actor_id, at)?;
        repo.save_charge(&c)?;
        finish(repo, a, cmd, &c.id, at)?;
    }
    Ok(c)
}
