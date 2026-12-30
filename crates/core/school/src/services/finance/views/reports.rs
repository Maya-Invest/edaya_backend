use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ReportView {
    Reconcile,
    Aging,
    OpenCharges,
    Overview,
    FeeOverview,
}

pub fn report(
    repo: &impl Finance,
    s: &Session,
    view: ReportView,
    q: Filter,
    at: Instant,
) -> Result<Value> {
    use ReportView::*;
    let purpose = match view {
        Reconcile => Purpose::Reconcile,
        Aging | OpenCharges => Purpose::Aging,
        Overview | FeeOverview => Purpose::Summary,
    };
    let r = app::report(repo, &s.actor, &q, purpose)?;
    let b = &r.books;
    let mut v = present(json!({"schoolId":q.school_id,"academicYearId":q.academic_year_id}));
    match purpose {
        Purpose::Reconcile => {
            let (accounts, charges, balanced) = accounts::checks(b, true)?;
            v["accounts"] = Value::Array(accounts);
            v["charges"] = Value::Array(charges);
            v["balanced"] = json!(balanced);
        }
        Purpose::Summary => {
            let fee = q.fee_id.as_ref();
            if view == FeeOverview && fee.is_none() {
                return Err(Error::Invalid("Missing fee ID"));
            }
            let totals = Totals::for_charges(
                b.charges
                    .iter()
                    .filter(|c| fee.is_none_or(|id| r.services.get(&c.enrollment_id) == Some(id))),
                at,
            )?;
            let (received, refunded, credit) = if fee.is_some() {
                (0, 0, 0)
            } else {
                (
                    b.receipts("receipt")?,
                    b.receipts("disbursement")?,
                    sum(b.accounts.iter().map(|a| a.available_balance))?,
                )
            };
            return Ok(
                json!({"schoolId":q.school_id,"academicYearId":q.academic_year_id,"currency":r.currency,"scope":"authorized","received":received,"refunded":refunded,
                "netCollected":received-refunded,"availableCredit":credit,"outstanding":totals.outstanding,"overdue":totals.overdue,"overdueStudents":totals.late,
                "studentsAssigned":totals.assigned,"netBilled":totals.net,"applied":totals.applied}),
            );
        }
        Purpose::Aging => {
            let aging = view == Aging;
            let charges=b.charges.iter().filter(|c|c.remaining()>0&&(!aging||c.overdue(at)>0)).map(|c|{
                let mut row=present(json!({"chargeId":c.id,"studentId":c.student_id,"label":c.label,"remainingAmount":c.remaining(),"overdueAmount":c.overdue(at),"dueDate":c.due_date.map(iso)}));
                if !aging{row["status"]=json!(c.status)}
                row
            }).collect::<Vec<_>>();
            if aging {
                let totals = Totals::for_charges(b.charges.iter(), at)?;
                v["currency"] = json!(r.currency);
                v["overdueCount"] = json!(charges.len());
                v["overdueAmount"] = json!(totals.overdue);
                v["outstandingAmount"] = json!(totals.outstanding);
            }
            v["charges"] = Value::Array(charges)
        }
    }
    Ok(v)
}
