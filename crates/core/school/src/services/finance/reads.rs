use super::*;
use crate::domain::access::authorization::StudentScope;
use std::collections::{HashMap, HashSet};
pub(crate) fn one(student: &StudentId, year: &YearId) -> YearScopes {
    vec![(
        year.clone(),
        StudentScope {
            all: false,
            ids: vec![student.clone()],
            classes: vec![],
        },
    )]
}
fn scope(
    repo: &impl Finance,
    a: &Actor,
    permissions: &[&str],
    allow_family: bool,
) -> Result<YearScopes> {
    let years = repo.school_years()?;
    if allow_family && a.profile().kind == Kind::Guardian {
        let children = repo
            .children(a.require_guardian()?)?
            .into_iter()
            .filter(|s| a.require_child(&s.id).is_ok())
            .map(|s| s.id)
            .collect::<Vec<_>>();
        if children.is_empty() {
            return Err(Error::Forbidden);
        }
        return Ok(years
            .into_iter()
            .filter(|y| a.year().is_none_or(|id| &y.id == id))
            .map(|y| {
                (
                    y.id,
                    StudentScope {
                        all: false,
                        ids: children.clone(),
                        classes: vec![],
                    },
                )
            })
            .collect());
    }
    a.require_staff(&a.profile().school_id)?;
    let scopes = crate::services::read_models::records::year_scopes(
        a,
        &years,
        &repo.classes()?,
        permissions,
    )?;
    if scopes.is_empty() {
        return Err(Error::Forbidden);
    }
    Ok(scopes)
}
pub fn catalog(repo: &impl Finance, a: &Actor) -> Result<Vec<Service>> {
    let years = scope(repo, a, &[READ, "FINANCIAL_CONFIG_READ"], false)?
        .into_iter()
        .filter(|(_, g)| g.all)
        .map(|v| v.0)
        .collect::<Vec<_>>();
    if years.is_empty() {
        return Err(Error::Forbidden);
    }
    repo.catalog(&years)
}
pub fn subscriptions(repo: &impl Finance, a: &Actor) -> Result<Vec<Subscription>> {
    repo.subscriptions(&scope(repo, a, &[READ, "FINANCIAL_CONFIG_READ"], false)?)
}
pub fn charges(repo: &impl Finance, a: &Actor) -> Result<Vec<Charge>> {
    repo.charges(&scope(repo, a, &[READ], true)?)
}

fn ledger_scope(repo: &impl Finance, a: &Actor) -> Result<YearScopes> {
    scope(repo, a, &[READ], false)
}

pub fn accounts(repo: &impl Finance, a: &Actor) -> Result<Vec<Account>> {
    Ok(repo.ledger(&ledger_scope(repo, a)?)?.accounts)
}
pub fn payments(repo: &impl Finance, a: &Actor) -> Result<Vec<Payment>> {
    Ok(repo.ledger(&ledger_scope(repo, a)?)?.payments)
}

pub struct LedgerLookup<'a, R> {
    repo: &'a R,
    scope: YearScopes,
}

pub fn ledger_lookup<'a, R: Finance>(repo: &'a R, a: &Actor) -> Result<LedgerLookup<'a, R>> {
    Ok(LedgerLookup {
        repo,
        scope: ledger_scope(repo, a)?,
    })
}

impl<R: Finance> LedgerLookup<'_, R> {
    pub fn account(&self, id: &str) -> Result<Account> {
        self.repo
            .visible_account(&self.scope, id)?
            .ok_or(Error::Missing)
    }

    pub fn payment(&self, id: &str) -> Result<Payment> {
        self.repo
            .visible_payment(&self.scope, id)?
            .ok_or(Error::Missing)
    }
}

pub struct Statement {
    pub student: StudentId,
    pub year: YearId,
    pub currency: String,
    pub books: Books,
}
pub fn statement(repo: &impl Finance, a: &Actor, q: Scope, family: bool) -> Result<Statement> {
    if family || a.profile().kind == Kind::Guardian {
        a.require_child(&q.student_id)?;
        if a.year().is_some_and(|y| y != &q.academic_year_id) {
            return Err(Error::Forbidden);
        }
    } else {
        access(repo, a, READ, &q.student_id, &q.academic_year_id)?
    }
    let code = currency(repo)?;
    let mut books = repo.ledger(&one(&q.student_id, &q.academic_year_id))?;
    books.validate(&code)?;
    if q.currency.is_some_and(|v| v != code) {
        books.accounts.clear()
    }
    Ok(Statement {
        student: q.student_id,
        year: q.academic_year_id,
        currency: code,
        books,
    })
}
pub fn account(repo: &impl Finance, a: &Actor, id: &str, reconcile: bool) -> Result<Statement> {
    let row = repo.account(id)?.ok_or(Error::Forbidden)?;
    if reconcile && !a.school_grant("FINANCIAL_REPORT_READ") {
        return Err(Error::Forbidden);
    }
    statement(
        repo,
        a,
        Scope {
            student_id: row.student_id,
            academic_year_id: row.academic_year_id,
            currency: None,
        },
        false,
    )
}
pub fn related(repo: &impl Finance, a: &Actor, year: YearId) -> Result<Vec<Statement>> {
    repo.children(a.require_guardian()?)?
        .into_iter()
        .map(|row| {
            statement(
                repo,
                a,
                Scope {
                    student_id: row.id,
                    academic_year_id: year.clone(),
                    currency: None,
                },
                true,
            )
        })
        .collect()
}
pub struct Person {
    pub name: String,
    pub class: Option<ClassId>,
}
pub struct Report {
    pub books: Books,
    pub currency: String,
    pub services: HashMap<String, String>,
    pub people: HashMap<StudentId, Person>,
}
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Purpose {
    Reconcile,
    Aging,
    Summary,
    Pages,
}
fn report_scope(
    repo: &impl Finance,
    a: &Actor,
    q: &Filter,
    use_case: Purpose,
) -> Result<YearScopes> {
    a.require_staff(&q.school_id)?;
    let permission = match use_case {
        Purpose::Reconcile => {
            if !a.school_grant("FINANCIAL_REPORT_READ") {
                return Err(Error::Forbidden);
            }
            "FINANCIAL_REPORT_READ"
        }
        Purpose::Aging => "OVERDUE_BALANCE_READ",
        _ => READ,
    };
    let mut rules = scope(repo, a, &[permission], false)?;
    rules.retain(|(y, _)| q.academic_year_id.as_ref().is_none_or(|id| id == y));
    Ok(rules)
}

pub(super) fn page_scope(repo: &impl Finance, a: &Actor, q: &Filter) -> Result<YearScopes> {
    let rules = report_scope(repo, a, q, Purpose::Pages)?;
    let unit = currency(repo)?;
    if let Some(other) = repo.other_currency(&rules, &unit)? {
        agreement(&unit, &other)?;
    }
    q.academic_year_id
        .as_ref()
        .ok_or(Error::Invalid("Year required"))?;
    Ok(rules)
}

pub fn report(repo: &impl Finance, a: &Actor, q: &Filter, use_case: Purpose) -> Result<Report> {
    let rules = report_scope(repo, a, q, use_case)?;
    let mut books = repo.ledger(&rules)?;
    if use_case == Purpose::Reconcile {
        let mut allowed = crate::services::read_models::records::year_scopes(
            a,
            &repo.school_years()?,
            &repo.classes()?,
            &["OVERDUE_BALANCE_READ"],
        )?;
        allowed.retain(|(y, _)| q.academic_year_id.as_ref().is_none_or(|id| id == y));
        books.charges = repo.charges(&allowed)?;
    }
    let currency = currency(repo)?;
    books.validate(&currency)?;
    let mut services = HashMap::new();
    let mut people = HashMap::new();
    if matches!(use_case, Purpose::Summary | Purpose::Pages) {
        let year = q
            .academic_year_id
            .as_ref()
            .ok_or(Error::Invalid("Year required"))?;
        if let Some(id) = &q.fee_id
            && use_case == Purpose::Summary
            && !catalog(repo, a)?
                .iter()
                .any(|f| &f.id == id && &f.academic_year_id == year)
        {
            return Err(fail(
                "NOT_FOUND",
                "Fee not found in the selected academic year",
            ));
        }
        for r in repo.subscriptions(&rules)? {
            services.insert(r.id, r.catalog_service_id);
        }
        if use_case == Purpose::Pages {
            let students = books
                .charges
                .iter()
                .map(|c| &c.student_id)
                .chain(books.accounts.iter().map(|a| &a.student_id))
                .collect::<HashSet<_>>();
            for s in students {
                let student = repo.student(s)?;
                let class = repo
                    .history(s)?
                    .into_iter()
                    .find(|e| e.active() && &e.academic_year_id == year)
                    .map(|e| e.class_group_id);
                people.insert(
                    s.clone(),
                    Person {
                        name: format!("{} {}", student.first_name, student.last_name),
                        class,
                    },
                );
            }
        }
    }
    Ok(Report {
        books,
        currency,
        people,
        services,
    })
}
pub struct Totals {
    pub outstanding: i64,
    pub overdue: i64,
    pub expected: i64,
    pub applied: i64,
    pub net: i64,
    pub count: usize,
    pub assigned: usize,
    pub late: usize,
}
impl Totals {
    pub fn for_charges<'a>(charges: impl Iterator<Item = &'a Charge>, at: Instant) -> Result<Self> {
        let mut totals = Self {
            outstanding: 0,
            overdue: 0,
            expected: 0,
            applied: 0,
            net: 0,
            count: 0,
            assigned: 0,
            late: 0,
        };
        let mut assigned = HashSet::new();
        let mut late = HashSet::new();
        for c in charges.filter(|c| c.cancelled_at.is_none()) {
            let overdue = c.overdue(at).min(c.remaining());
            totals.outstanding = amount(totals.outstanding + c.remaining())?;
            totals.overdue = amount(totals.overdue + overdue)?;
            totals.expected = amount(totals.expected + c.expected_amount)?;
            totals.applied = amount(totals.applied + c.allocated_amount)?;
            totals.net = amount(totals.net + c.net())?;
            if c.status == "overdue" {
                totals.count += 1
            }
            if overdue > 0 {
                late.insert(&c.student_id);
            }
            assigned.insert(&c.student_id);
        }
        totals.assigned = assigned.len();
        totals.late = late.len();
        Ok(totals)
    }
}
impl Books {
    pub fn validate(&self, unit: &str) -> Result<()> {
        for v in self
            .accounts
            .iter()
            .map(|a| &a.currency)
            .chain(self.charges.iter().map(|c| &c.currency))
            .chain(self.entries.iter().map(|e| &e.currency))
            .chain(self.allocations.iter().map(|r| &r.currency))
            .chain(self.payments.iter().map(|p| &p.currency))
        {
            agreement(unit, v)?
        }
        Ok(())
    }
    pub fn receipts(&self, kind: &str) -> Result<i64> {
        sum(self
            .payments
            .iter()
            .filter(|v| v.status == "recorded" && v.kind == kind)
            .map(|v| v.amount))
    }
    pub fn labels(&self, payment: &Payment) -> Vec<&str> {
        let mut labels = vec![];
        for entry in self
            .allocations
            .iter()
            .filter(|v| v.kind == "settle" && v.caused_by_payment_id.as_ref() == Some(&payment.id))
        {
            if let Some(c) = self
                .charges
                .iter()
                .find(|c| c.id == entry.charge_id && c.cancelled_at.is_none())
                && !labels.contains(&c.label.as_str())
            {
                labels.push(c.label.as_str())
            }
        }
        labels
    }
}
