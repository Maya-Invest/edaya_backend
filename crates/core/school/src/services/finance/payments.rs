use super::*;
fn require(repo: &impl Finance, a: &Actor, id: &str, key: &str) -> Result<Account> {
    let account = repo.account(id)?.ok_or(Error::Forbidden)?;
    check(repo, a, &account, key)?;
    Ok(account)
}
fn check(repo: &impl Finance, a: &Actor, account: &Account, key: &str) -> Result<()> {
    if account.school_id != a.profile().school_id {
        return Err(Error::Forbidden);
    }
    access(repo, a, key, &account.student_id, &account.academic_year_id)?;
    agreement(&currency(repo)?, &account.currency)
}
fn resolve(
    repo: &impl Finance,
    a: &Actor,
    q: &Record,
    refund: bool,
    at: Instant,
) -> Result<Account> {
    let school = &a.profile().school_id;
    let code = currency(repo)?;
    let (student, year) = if let Some(id) = &q.account_id {
        if let Some(row) = repo.account(id)? {
            return Ok(row);
        }
        if refund {
            return Err(Error::Forbidden);
        }
        let address = id
            .strip_prefix(&format!("sya:{school}:"))
            .ok_or(Error::Forbidden)?;
        let (rest, unit) = address.rsplit_once(':').ok_or(Error::Forbidden)?;
        let (student, year) = rest.rsplit_once(':').ok_or(Error::Forbidden)?;
        agreement(&code, unit)?;
        (StudentId::new(student)?, YearId::new(year)?)
    } else {
        if refund {
            return Err(Error::Invalid("Refund account required"));
        }
        q.student_id
            .clone()
            .zip(q.academic_year_id.clone())
            .ok_or_else(|| {
                fail(
                    "ACCOUNT_REQUIRED",
                    "recordPayment requires accountId or studentId and academicYearId",
                )
            })?
    };
    let row = Account::open(school.clone(), student, year, code, at);
    if let Some(existing) = repo.account(&row.id)? {
        if existing.student_id != row.student_id
            || existing.academic_year_id != row.academic_year_id
        {
            return Err(Error::Forbidden);
        }
        return Ok(existing);
    }
    Ok(row)
}
fn preview_rows(repo: &impl Finance, account: &Account, plan: &Plan) -> Result<Preview> {
    let rows = repo.charges(&one(&account.student_id, &account.academic_year_id))?;
    for c in &rows {
        agreement(&account.currency, &c.currency)?
    }
    account.preview(&rows, plan)
}
pub fn preview(repo: &impl Finance, a: &Actor, q: AllocationPlan) -> Result<Preview> {
    let account = require(repo, a, &q.account_id, READ)?;
    preview_rows(repo, &account, &q.allocation)
}
fn post(
    repo: &impl Finance,
    account: &mut Account,
    source: &str,
    id: &str,
    value: i64,
    effective: Instant,
    at: Instant,
) -> Result<()> {
    let entry = account.post(repo.generate_id(), source, id, value, effective, at)?;
    repo.save_account(account)?;
    repo.append_entry(&entry)
}
fn settle(
    repo: &impl Finance,
    account: &mut Account,
    plan: &Plan,
    payment: Option<&Payment>,
    at: Instant,
) -> Result<Preview> {
    let preview = preview_rows(repo, account, plan)?;
    for line in &preview.allocations {
        let mut c = charge(repo, &line.charge_id)?;
        if !account.accepts(&c) {
            return Err(Error::Forbidden);
        }
        c.project(c.allocated_amount + line.amount, at)?;
        let allocation = account.settle(repo.generate_id(), line, payment, at);
        repo.append_allocation(&allocation)?;
        post(
            repo,
            account,
            "allocation_settle",
            &allocation.id,
            allocation.amount,
            allocation.effective_at,
            at,
        )?;
        repo.save_charge(&c)?;
    }
    Ok(preview)
}
pub fn allocate(repo: &impl Finance, a: &Actor, q: Apply, at: Instant) -> Result<Preview> {
    clean(&q.id)?;
    let mut account = require(repo, a, &q.account_id, ALLOCATE)?;
    let cmd = Command::Apply(&q);
    if let Some(Outcome::Applied(result)) = repo.prior_finance(a.profile(), cmd)? {
        return Ok(result);
    }
    let preview = settle(repo, &mut account, &q.allocation, None, at)?;
    repo.commit_finance(
        a.profile(),
        cmd,
        &Outcome::Applied(preview.clone()),
        &account.id,
        at,
    )?;
    Ok(preview)
}
fn payment(repo: &impl Finance, id: &str) -> Result<Payment> {
    repo.payment(id)?.ok_or(Error::Forbidden)
}
pub fn record(
    repo: &impl Finance,
    a: &Actor,
    refund: bool,
    q: Record,
    at: Instant,
) -> Result<Payment> {
    let mut account = resolve(repo, a, &q, refund, at)?;
    check(repo, a, &account, if refund { REVERSE } else { RECORD })?;
    let plan = q
        .allocation
        .as_ref()
        .filter(|v| !matches!(v, Plan::AccountOnly));
    if plan.is_some() {
        if refund {
            return Err(Error::Invalid("Cannot allocate a refund"));
        }
        check(repo, a, &account, ALLOCATE)?
    }
    let cmd = Command::Payment(refund, &q);
    if let Some(Outcome::Id(id)) = repo.prior_finance(a.profile(), cmd)? {
        let row = payment(repo, &id)?;
        if row.account_id != account.id {
            return Err(Error::Forbidden);
        }
        return Ok(row);
    }
    let row = account.payment(&q, refund, &a.profile().actor_id, at)?;
    if repo.payment(&row.id)?.is_some() {
        return Err(fail(
            "COMMAND_REPLAY_CONFLICT",
            "Payment ID was already used",
        ));
    }
    if let Some(v) = &row.reference
        && repo.has_reference(&row.academic_year_id, v, &row.id)?
    {
        return Err(fail(
            "PAYMENT_REFERENCE_DUPLICATE",
            format!("Payment reference {v} is already used in this school year"),
        ));
    }
    repo.save_account(&account)?;
    repo.save_payment(&row)?;
    post(
        repo,
        &mut account,
        if refund { "refund" } else { "payment_receipt" },
        &row.id,
        row.amount,
        row.payment_date,
        at,
    )?;
    if let Some(plan) = plan {
        settle(repo, &mut account, plan, Some(&row), at)?;
    }
    finish(repo, a, cmd, &row.id, at)?;
    Ok(row)
}
fn allocation(repo: &impl Finance, id: &str) -> Result<Allocation> {
    repo.allocation(id)?.ok_or(Error::Forbidden)
}
fn release_one(
    repo: &impl Finance,
    account: &mut Account,
    entry: Allocation,
    at: Instant,
) -> Result<Allocation> {
    if entry.account_id != account.id {
        return Err(Error::Forbidden);
    }
    if let Some(existing) = repo.reversal(&entry.id)? {
        return Ok(existing);
    }
    let reversed = entry.reverse(repo.generate_id(), at)?;
    let mut c = charge(repo, &entry.charge_id)?;
    if !account.accepts(&c) {
        return Err(Error::Forbidden);
    }
    c.project(c.allocated_amount - reversed.amount, at)?;
    repo.append_allocation(&reversed)?;
    post(
        repo,
        account,
        "allocation_reverse",
        &reversed.id,
        reversed.amount,
        at,
        at,
    )?;
    repo.save_charge(&c)?;
    Ok(reversed)
}
pub fn release(
    repo: &impl Finance,
    a: &Actor,
    q: ReverseAllocation,
    at: Instant,
) -> Result<Allocation> {
    let entry = allocation(repo, &q.allocation_id)?;
    let mut account = require(repo, a, &entry.account_id, ALLOCATE)?;
    let cmd = Command::Release(&q);
    if let Some(Outcome::Id(id)) = repo.prior_finance(a.profile(), cmd)? {
        return allocation(repo, &id);
    }
    let reversed = release_one(repo, &mut account, entry, at)?;
    finish(repo, a, cmd, &reversed.id, at)?;
    Ok(reversed)
}
pub fn reverse(repo: &impl Finance, a: &Actor, q: ReversePayment, at: Instant) -> Result<Payment> {
    let mut row = payment(repo, &q.payment_id)?;
    let mut account = require(repo, a, &row.account_id, REVERSE)?;
    let cmd = Command::Reverse(&q);
    if repo.prior_finance(a.profile(), cmd)?.is_some() {
        return Ok(row);
    }
    if row.kind != "receipt" {
        return Err(fail(
            "INVALID_PAYMENT_REVERSAL",
            format!("Payment {} is not a recorded receipt", row.id),
        ));
    }
    if row.status != "reversed" {
        for id in &q.reverse_allocation_ids {
            release_one(repo, &mut account, allocation(repo, id)?, at)?;
        }
        if account.available_balance < row.amount {
            return Err(fail(
                "PAYMENT_REVERSAL_INSUFFICIENT_FUNDS",
                "Payment reversal needs enough available funds or explicit allocation reversals",
            ));
        }
        post(
            repo,
            &mut account,
            "payment_reversal",
            &row.id,
            row.amount,
            at,
            at,
        )?;
        row.status = "reversed".into();
        row.reversed_by_id = Some(a.profile().actor_id.clone());
        row.reversed_at = Some(at);
        repo.save_payment(&row)?;
    }
    finish(repo, a, cmd, &row.id, at)?;
    Ok(row)
}
