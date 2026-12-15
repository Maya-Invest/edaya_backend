use super::*;
use crate::domain::academics::academic;
impl Service {
    pub fn create(school: SchoolId, q: &ServiceEdit, at: Instant) -> Result<Self> {
        let name = clean(q.name.as_deref().unwrap_or_default())?;
        let mut service = Self {
            id: clean(&q.id)?,
            school_id: school,
            academic_year_id: q
                .academic_year_id
                .clone()
                .ok_or(Error::Invalid("Year required"))?,
            short_name: academic::short_name(&name, q.short_name.as_deref())?,
            name,
            description: None,
            category: "tuition".into(),
            auto_billing: Automatic::Off,
            billing_kind: "one_time".into(),
            default_price: 0,
            currency: clean(q.currency.as_deref().unwrap_or_default())?,
            billing_terms: q
                .billing_terms
                .clone()
                .ok_or(Error::Invalid("Terms required"))?,
            status: q.status.clone().unwrap_or_else(|| "draft".into()),
            created_at: at,
            updated_at: None,
        };
        service.validate(q)?;
        Ok(service)
    }
    pub fn change(&mut self, verb: Action, q: &ServiceEdit, at: Instant) -> Result<()> {
        let status = match verb {
            Action::Create => {
                return Err(fail("COMMAND_REPLAY_CONFLICT", "Service already exists"));
            }
            Action::Activate => "active",
            Action::Archive => "archived",
            Action::Edit => {
                if self.status == "archived" {
                    return Err(fail(
                        "CATALOG_ARCHIVED",
                        format!("Catalog service {} is archived", self.id),
                    ));
                }
                self.validate(q)?;
                if let Some(value) = q.short_name.as_deref() {
                    self.short_name = academic::short_name(&self.name, Some(value))?;
                }
                self.updated_at = Some(at);
                return Ok(());
            }
        };
        if self.status != status {
            self.status = status.into();
            self.updated_at = Some(at)
        }
        Ok(())
    }
    fn validate(&mut self, q: &ServiceEdit) -> Result<()> {
        if let Some(v) = &q.name {
            self.name = clean(v)?
        }
        if let Some(v) = &q.description {
            self.description = v.as_deref().map(clean).transpose()?
        }
        if let Some(v) = &q.category {
            self.category = v.clone()
        }
        if let Some(v) = &q.auto_billing {
            self.auto_billing = v.clone()
        }
        if let Some(v) = &q.billing_terms {
            self.billing_terms = v.clone()
        }
        if let Some(v) = q.default_price {
            self.default_price = amount(v)?
        }
        if self.default_price <= 0
            || self.billing_terms.kind != "one_time"
            || !matches!(
                self.category.as_str(),
                "tuition" | "transport" | "meals" | "activities" | "materials" | "other"
            )
            || !matches!(self.status.as_str(), "active" | "draft" | "archived")
        {
            return Err(Error::Invalid("Invalid catalog configuration"));
        }
        let mut percent = 0.0;
        for part in &mut self.billing_terms.installments {
            part.label = clean(&part.label)?;
            if part.percentage <= 0.0 || !part.percentage.is_finite() {
                return Err(Error::Invalid("Invalid installment percentage"));
            }
            percent += part.percentage;
        }
        if !self.billing_terms.installments.is_empty() && (percent * 100.0).round() != 10000.0 {
            return Err(Error::Invalid("Installment percentages must total 100"));
        }
        Ok(())
    }
    pub fn enroll(
        &self,
        id: String,
        student: StudentId,
        price: Option<i64>,
        automation: Option<Automation>,
        at: Instant,
    ) -> Result<Subscription> {
        if self.status != "active" {
            return Err(fail(
                "CATALOG_INACTIVE",
                format!("Catalog service {} is not active", self.id),
            ));
        }
        let accepted_terms = Agreement {
            catalog_service_id: self.id.clone(),
            name: self.name.clone(),
            category: self.category.clone(),
            currency: self.currency.clone(),
            price: amount(price.unwrap_or(self.default_price))?,
            billing_kind: self.billing_kind.clone(),
            billing_terms: self.billing_terms.clone(),
            installment_templates: self.billing_terms.installments.clone(),
        };
        Ok(Subscription {
            id,
            school_id: self.school_id.clone(),
            student_id: student,
            catalog_service_id: self.id.clone(),
            academic_year_id: self.academic_year_id.clone(),
            status: "active".into(),
            source: if automation.is_some() {
                "automatic"
            } else {
                "staff"
            }
            .into(),
            automation,
            accepted_terms,
            enrolled_at: at,
            cancelled_at: None,
            cancellation_reason: None,
            cancelled_by_id: None,
            created_at: at,
            updated_at: None,
        })
    }
}
impl Subscription {
    pub fn charge(&self, due: Option<Instant>, at: Instant) -> Result<Charge> {
        if self.status != "active" {
            return Err(fail("ENROLLMENT_INACTIVE", "Enrollment is not active"));
        }
        let terms = &self.accepted_terms;
        let due = due.or(terms.billing_terms.single_due_date);
        let mut installments = Vec::new();
        let mut unassigned = amount(terms.price)?;
        let n = terms.installment_templates.len();
        for i in 0..n.max(1) {
            let part = terms.installment_templates.get(i);
            let expected_amount = if let Some(p) = part.filter(|_| i + 1 < n) {
                (terms.price as f64 * p.percentage / 100.0).round() as i64
            } else {
                unassigned
            };
            unassigned = amount(unassigned - expected_amount)?;
            installments.push(Installment {
                id: format!("{}-installment-{}", self.id, i + 1),
                label: part.map_or_else(|| "Due".into(), |p| p.label.clone()),
                expected_amount,
                due_date: part.and_then(|p| p.due_date).or(due),
            });
        }
        Ok(Charge {
            id: self.id.clone(),
            school_id: self.school_id.clone(),
            student_id: self.student_id.clone(),
            enrollment_id: self.id.clone(),
            academic_year_id: self.academic_year_id.clone(),
            label: terms.name.clone(),
            expected_amount: terms.price,
            allocated_amount: 0,
            adjustment_amount: 0,
            adjustment_reason: None,
            adjusted_by_id: None,
            adjusted_at: None,
            waiver_amount: 0,
            waiver_reason: None,
            waived_by_id: None,
            waived_at: None,
            currency: terms.currency.clone(),
            due_date: due.or_else(|| installments.last().and_then(|p| p.due_date)),
            status: "pending".into(),
            cancellation_reason: None,
            cancelled_by_id: None,
            cancelled_at: None,
            installments,
            created_at: at,
            updated_at: None,
        })
    }
}
impl Charge {
    pub fn net(&self) -> i64 {
        if self.cancelled_at.is_some() {
            0
        } else {
            (self.expected_amount - self.adjustment_amount - self.waiver_amount).max(0)
        }
    }
    pub fn remaining(&self) -> i64 {
        (self.net() - self.allocated_amount).max(0)
    }
    pub fn dues(&self) -> Vec<(&Installment, i64)> {
        if self.cancelled_at.is_some() {
            return Vec::new();
        }
        let mut parts = self.installments.iter().collect::<Vec<_>>();
        parts.sort_by_key(|v| (v.due_date.unwrap_or(Instant::MAX_UTC), &v.id));
        let mut paid = self.allocated_amount;
        parts
            .into_iter()
            .map(|p| {
                let used = p.expected_amount.min(paid);
                paid -= used;
                (p, p.expected_amount - used)
            })
            .collect()
    }
    pub fn overdue(&self, at: Instant) -> i64 {
        self.dues()
            .into_iter()
            .filter(|(p, _)| p.due_date.is_some_and(|d| d < at))
            .map(|(_, v)| v)
            .sum()
    }
    pub fn project(&mut self, paid: i64, at: Instant) -> Result<()> {
        if paid > self.net() {
            return Err(fail(
                "ALLOCATION_EXCEEDS_CHARGE",
                "Allocation exceeds remaining obligation",
            ));
        }
        self.allocated_amount = amount(paid)?;
        self.status = if self.cancelled_at.is_some() {
            "cancelled"
        } else if self.remaining() == 0 {
            if self.waiver_amount > 0 && self.allocated_amount == 0 {
                "waived"
            } else {
                "paid"
            }
        } else if self.overdue(at) > 0 {
            "overdue"
        } else if self.allocated_amount > 0 {
            "partial"
        } else {
            "pending"
        }
        .into();
        self.updated_at = Some(at);
        Ok(())
    }
    pub fn reduce(
        &mut self,
        change: Change,
        q: &Reduction,
        actor: &ActorId,
        at: Instant,
    ) -> Result<()> {
        let reason = Some(clean(&q.reason)?);
        if self.cancelled_at.is_some() {
            return Err(fail(
                "CANCELLED_CHARGE_ADJUSTMENT",
                "Charge has been cancelled",
            ));
        }
        match change {
            Change::Adjust => {
                if self.adjusted_at.is_some() {
                    return Err(fail(
                        "ALREADY_ADJUSTED_CHARGE",
                        "This charge already has an adjustment",
                    ));
                }
                let v = q.adjustment_amount.unwrap_or_default();
                if v <= 0 {
                    return Err(fail(
                        "INVALID_ADJUSTMENT_AMOUNT",
                        "adjustmentAmount must be strictly positive",
                    ));
                }
                self.adjustment_amount = amount(v)?;
                self.adjustment_reason = reason;
                self.adjusted_by_id = Some(actor.clone());
                self.adjusted_at = Some(at);
            }
            Change::Waive => {
                if self.waived_at.is_some() {
                    return Err(fail(
                        "ALREADY_WAIVED_CHARGE",
                        "This charge already has a waiver",
                    ));
                }
                let v = q.waiver_amount.unwrap_or_else(|| self.remaining());
                if v <= 0 {
                    return Err(fail(
                        "INVALID_WAIVER_AMOUNT",
                        "waiverAmount must be strictly positive",
                    ));
                }
                self.waiver_amount = amount(v)?;
                self.waiver_reason = reason;
                self.waived_by_id = Some(actor.clone());
                self.waived_at = Some(at);
            }
            Change::Cancel => {
                if self.allocated_amount > 0 {
                    return Err(fail(
                        "CHARGE_HAS_ACTIVE_ALLOCATIONS",
                        "Cannot cancel a charge with active allocations",
                    ));
                }
                self.cancellation_reason = reason;
                self.cancelled_by_id = Some(actor.clone());
                self.cancelled_at = Some(at);
            }
        }
        if self.allocated_amount + self.adjustment_amount + self.waiver_amount
            > self.expected_amount
        {
            return Err(fail(
                "ADJUSTMENT_BELOW_SETTLEMENT",
                "Adjustments and waivers must not reduce a charge below active settlement",
            ));
        }
        self.project(self.allocated_amount, at)
    }
}
