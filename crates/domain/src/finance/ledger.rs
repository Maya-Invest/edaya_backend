use super::*;
use std::collections::{HashMap, HashSet};

impl Account {
    pub fn open(
        school: SchoolId,
        student: StudentId,
        year: YearId,
        currency: String,
        at: Instant,
    ) -> Self {
        Self {
            id: format!("sya:{school}:{student}:{year}:{currency}"),
            school_id: school,
            student_id: student,
            academic_year_id: year,
            currency,
            available_balance: 0,
            created_at: at,
            updated_at: None,
        }
    }
    pub fn accepts(&self, c: &Charge) -> bool {
        c.student_id == self.student_id
            && c.school_id == self.school_id
            && c.academic_year_id == self.academic_year_id
            && c.currency == self.currency
    }
    pub fn preview(&self, charges: &[Charge], plan: &Plan) -> Result<Preview> {
        let mut out = Preview {
            account_id: self.id.clone(),
            available_before: self.available_balance,
            available_after: self.available_balance,
            allocations: vec![],
        };
        let mut projected = HashMap::new();
        let mut assign = |charge: &Charge, v: i64| -> Result<()> {
            let need = projected
                .entry(charge.id.clone())
                .or_insert(charge.remaining());
            if v <= 0 || v > *need {
                return Err(fail(
                    "ALLOCATION_EXCEEDS_CHARGE",
                    format!(
                        "Allocation exceeds remaining obligation on charge {}",
                        charge.id
                    ),
                ));
            }
            if v > out.available_after {
                return Err(fail(
                    "NEGATIVE_AVAILABLE_FUNDS",
                    "Allocation exceeds available account funds",
                ));
            }
            *need -= v;
            out.available_after -= v;
            out.allocations.push(Line {
                charge_id: charge.id.clone(),
                amount: v,
                label: charge.label.clone(),
            });
            Ok(())
        };
        let mut open = charges
            .iter()
            .filter(|c| c.cancelled_at.is_none() && self.accepts(c))
            .collect::<Vec<_>>();
        match plan {
            Plan::AccountOnly => {}
            Plan::Fifo => {
                let mut remaining = self.available_balance;
                open.sort_by_key(|c| (c.due_date.unwrap_or(Instant::MAX_UTC), c.created_at, &c.id));
                for c in open {
                    let v = c.remaining().min(remaining);
                    if v > 0 {
                        assign(c, v)?;
                        remaining -= v
                    }
                    if remaining == 0 {
                        break;
                    }
                }
            }
            Plan::Targeted { targets } => {
                if targets.is_empty() {
                    return Err(Error::Invalid("Missing allocation targets"));
                }
                for t in targets {
                    let c = open.iter().find(|c| c.id == t.charge_id).ok_or_else(|| {
                        fail(
                            "CHARGE_STUDENT_MISMATCH",
                            format!(
                                "Charge {} is not an open charge on this account",
                                t.charge_id
                            ),
                        )
                    })?;
                    assign(c, t.amount)?;
                }
            }
        }
        Ok(out)
    }
    pub fn post(
        &mut self,
        id: String,
        kind: &str,
        source: &str,
        value: i64,
        effective: Instant,
        at: Instant,
    ) -> Result<Entry> {
        let credit = match kind {
            "payment_receipt" | "allocation_reverse" => true,
            "payment_reversal" | "refund" | "allocation_settle" => false,
            _ => return Err(Error::Storage),
        };
        if amount(value)? == 0 {
            return Err(Error::Invalid("Zero ledger entry"));
        }
        if !credit && self.available_balance < value {
            return Err(fail(
                "NEGATIVE_AVAILABLE_FUNDS",
                "Available funds cannot become negative",
            ));
        }
        let balance = amount(self.available_balance + if credit { value } else { -value })?;
        self.available_balance = balance;
        self.updated_at = Some(at);
        Ok(Entry {
            id: format!("sae-{id}"),
            school_id: self.school_id.clone(),
            account_id: self.id.clone(),
            direction: if credit { "credit" } else { "debit" }.into(),
            amount: value,
            currency: self.currency.clone(),
            source_kind: kind.into(),
            source_id: source.into(),
            effective_at: effective,
            recorded_at: at,
            resulting_available_balance: balance,
            created_at: at,
        })
    }
    pub fn payment(&self, q: &Record, refund: bool, by: &ActorId, at: Instant) -> Result<Payment> {
        if q.amount <= 0 {
            return Err(fail(
                "INVALID_PAYMENT_AMOUNT",
                "Payment amount must be strictly positive",
            ));
        }
        if refund && q.amount > self.available_balance {
            return Err(fail(
                "REFUND_EXCEEDS_AVAILABLE",
                "Refund cannot exceed available funds",
            ));
        }
        if !matches!(
            q.method.as_str(),
            "cash" | "card" | "bank_transfer" | "mobile_money" | "other"
        ) {
            return Err(Error::Invalid("Invalid payment method"));
        }
        Ok(Payment {
            id: clean(&q.id)?,
            school_id: self.school_id.clone(),
            account_id: self.id.clone(),
            academic_year_id: self.academic_year_id.clone(),
            kind: if refund { "disbursement" } else { "receipt" }.into(),
            amount: amount(q.amount)?,
            currency: self.currency.clone(),
            payment_date: q.payment_date,
            method: q.method.clone(),
            status: "recorded".into(),
            reference: q.reference.as_deref().map(clean).transpose()?,
            notes: q.notes.as_deref().map(clean).transpose()?,
            recorded_by_id: by.clone(),
            reversed_at: None,
            reversed_by_id: None,
            created_at: at,
        })
    }
    pub fn settle(
        &self,
        id: String,
        line: &Line,
        payment: Option<&Payment>,
        at: Instant,
    ) -> Allocation {
        Allocation {
            id: format!("alloc-{id}"),
            school_id: self.school_id.clone(),
            account_id: self.id.clone(),
            charge_id: line.charge_id.clone(),
            amount: line.amount,
            currency: self.currency.clone(),
            kind: "settle".into(),
            caused_by_payment_id: payment.map(|p| p.id.clone()),
            reverses_allocation_id: None,
            effective_at: payment.map_or(at, |p| p.payment_date),
            recorded_at: at,
            created_at: at,
        }
    }
}
impl Allocation {
    pub fn reverse(&self, id: String, at: Instant) -> Result<Self> {
        if self.kind != "settle" {
            return Err(fail(
                "ALLOCATION_ALREADY_DEALLOCATED",
                "Allocation is already reversed",
            ));
        }
        Ok(Self {
            id: format!("alloc-rev-{id}"),
            kind: "reverse".into(),
            reverses_allocation_id: Some(self.id.clone()),
            effective_at: at,
            recorded_at: at,
            created_at: at,
            ..self.clone()
        })
    }
    pub fn active(rows: &[Self]) -> Vec<&Self> {
        let reversed = rows
            .iter()
            .filter_map(|v| v.reverses_allocation_id.as_ref())
            .collect::<HashSet<_>>();
        rows.iter()
            .filter(|r| r.kind == "settle" && !reversed.contains(&r.id))
            .collect()
    }
}
impl Entry {
    pub fn balance(rows: &[Self]) -> Result<i64> {
        let total = rows
            .iter()
            .map(|r| {
                if r.direction == "credit" {
                    r.amount as i128
                } else {
                    -(r.amount as i128)
                }
            })
            .sum::<i128>();
        i64::try_from(total).map_err(|_| Error::Storage)
    }
}
