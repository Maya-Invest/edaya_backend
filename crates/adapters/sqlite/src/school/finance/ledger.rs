use crate::{Sql, Store, common::digest, common::encode};
use edaya_school::domain::{Error, GradeId, Instant, Profile, Result, StudentId, YearId};

use crate::school::read_models::records::year_grants;
use crate::school::receipts::Receipt;
use edaya_school::domain::finance::{Change, *};
use edaya_school::ports::{
    finance::{BillingRow, Books, Command, Finance, Page, PaymentRow},
    read_models::YearScopes,
};
use serde_json::json;

fn replay(p: &Profile, cmd: Command<'_>) -> Result<Receipt> {
    match cmd {
        Command::Service(verb, q) => {
            let action = match verb {
                Action::Create => "createCatalogService",
                Action::Edit => "updateCatalogService",
                Action::Activate => "activateCatalogService",
                Action::Archive => "archiveCatalogService",
            };
            Receipt::new(
                p,
                action,
                if verb == Action::Create {
                    &q.id
                } else {
                    q.request_id
                        .as_deref()
                        .ok_or(Error::Invalid("Missing request identifier"))?
                },
                q,
            )
        }
        Command::Reduction(verb, q) => Receipt::new(
            p,
            match verb {
                Change::Adjust => "adjustStudentCharge",
                Change::Waive => "waiveStudentCharge",
                Change::Cancel => "cancelStudentCharge",
            },
            &q.request_id,
            q,
        ),
        Command::Enroll(q) => Receipt::new(p, "enrollStudentsInService", &q.id, q),
        Command::Withdraw(q) => Receipt::new(p, "cancelServiceEnrollment", &q.enrollment_id, q),
        Command::Payment(refund, q) => Receipt::new(
            p,
            if refund {
                "refundAvailableBalance"
            } else {
                "recordPayment"
            },
            &q.id,
            q,
        ),
        Command::Apply(q) => Receipt::new(p, "allocateAccountBalance", &q.id, q),
        Command::Reverse(q) => Receipt::new(p, "reversePayment", &q.payment_id, q),
        Command::Release(q) => Receipt::new(p, "reverseAllocation", &q.allocation_id, q),
        Command::Retry(q) => Receipt::new(p, "retryAutoBilling", &q.request_id, q),
    }
}

// Seek the requested years first. The correlated test still applies the
// student and class grants belonging to each individual year.
pub(in crate::school) const VISIBLE:&str=" WHERE r.year IN (SELECT value->>'$.id' FROM json_each(?1))
    AND EXISTS(SELECT 1 FROM json_each(?1) y WHERE y.value->>'$.id'=r.year AND (y.value->>'$.all'
    OR r.student IN (SELECT value FROM json_each(y.value,'$.ids'))
    OR EXISTS (SELECT 1 FROM enrollments e WHERE e.student=r.student AND e.status='active' AND e.doc->>'$.academicYearId'=r.year
       AND e.class IN (SELECT value FROM json_each(y.value,'$.classes')))))";
impl<D: Sql> Finance for Store<D> {
    fn service(&self, id: &str) -> Result<Option<Service>> {
        Ok(self
            .query("SELECT doc FROM fee_catalog WHERE id=?", &[id])?
            .pop())
    }
    fn save_service(&self, v: &Service) -> Result<()> {
        self.0.execute(
            "INSERT INTO fee_catalog(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(v)?],
        )
    }
    fn subscription(&self, id: &str) -> Result<Option<Subscription>> {
        Ok(self
            .query("SELECT doc FROM fee_enrollments WHERE id=?", &[id])?
            .pop())
    }
    fn save_subscription(&self, v: &Subscription) -> Result<()> {
        self.0.execute("INSERT INTO fee_enrollments(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn charge(&self, id: &str) -> Result<Option<Charge>> {
        Ok(self
            .query("SELECT doc FROM fee_charges WHERE id=?", &[id])?
            .pop())
    }

    fn visible_account(&self, scope: &YearScopes, id: &str) -> Result<Option<Account>> {
        Ok(self
            .query(
                &format!("SELECT r.doc FROM fee_accounts r {VISIBLE} AND r.id=?2"),
                &[&encode(&year_grants(scope))?, id],
            )?
            .pop())
    }

    fn visible_payment(&self, scope: &YearScopes, id: &str) -> Result<Option<Payment>> {
        Ok(self.query(
            &format!("SELECT b.doc FROM fee_payments b JOIN fee_accounts r ON r.id=b.account {VISIBLE} AND b.id=?2"),
            &[&encode(&year_grants(scope))?, id],
        )?.pop())
    }

    fn account(&self, id: &str) -> Result<Option<Account>> {
        Ok(self
            .query("SELECT doc FROM fee_accounts WHERE id=?", &[id])?
            .pop())
    }
    fn save_account(&self, v: &Account) -> Result<()> {
        self.0.execute("INSERT INTO fee_accounts(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn payment(&self, id: &str) -> Result<Option<Payment>> {
        Ok(self
            .query("SELECT doc FROM fee_payments WHERE id=?", &[id])?
            .pop())
    }

    fn allocation(&self, id: &str) -> Result<Option<Allocation>> {
        Ok(self
            .query("SELECT doc FROM fee_allocations WHERE id=?", &[id])?
            .pop())
    }
    fn append_allocation(&self, v: &Allocation) -> Result<()> {
        self.0
            .execute("INSERT INTO fee_allocations(doc) VALUES(?)", &[&encode(v)?])
    }
    fn run_by_id(&self, id: &str) -> Result<Option<Run>> {
        Ok(self
            .query("SELECT doc FROM fee_runs WHERE id=?", &[id])?
            .pop())
    }
    fn save_run(&self, v: &Run) -> Result<()> {
        self.0.execute(
            "INSERT INTO fee_runs(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(v)?],
        )
    }
    fn catalog(&self, years: &[YearId]) -> Result<Vec<Service>> {
        self.query("SELECT doc FROM fee_catalog WHERE year IN (SELECT value FROM json_each(?)) ORDER BY id",&[&encode(&years)?])
    }
    fn assignments_for_fee(&self, fee: &str, student: &StudentId) -> Result<Vec<Subscription>> {
        self.query(
            "SELECT doc FROM fee_enrollments WHERE fee=? AND student=? ORDER BY id",
            &[fee, student.as_str()],
        )
    }
    fn subscriptions(&self, scope: &YearScopes) -> Result<Vec<Subscription>> {
        self.query(
            &format!("SELECT r.doc FROM fee_enrollments r {VISIBLE} ORDER BY r.id"),
            &[&encode(&year_grants(scope))?],
        )
    }
    fn charges(&self, scope: &YearScopes) -> Result<Vec<Charge>> {
        self.query(
            &format!("SELECT r.doc FROM fee_charges r {VISIBLE} ORDER BY r.id"),
            &[&encode(&year_grants(scope))?],
        )
    }
    fn other_currency(&self, scope: &YearScopes, expected: &str) -> Result<Option<String>> {
        // As in ledger(), the account controls visibility of every posting.
        let sql = format!("SELECT r.doc->'$.currency' AS doc FROM fee_charges r {VISIBLE} AND r.doc->>'$.currency' IS NOT ?2
            UNION ALL SELECT r.doc->'$.currency' FROM fee_accounts r {VISIBLE} AND r.doc->>'$.currency' IS NOT ?2
            UNION ALL SELECT b.doc->'$.currency' FROM fee_payments b JOIN fee_accounts r ON r.id=b.account {VISIBLE} AND b.doc->>'$.currency' IS NOT ?2
            UNION ALL SELECT b.doc->'$.currency' FROM fee_entries b JOIN fee_accounts r ON r.id=b.account {VISIBLE} AND b.doc->>'$.currency' IS NOT ?2
            UNION ALL SELECT b.doc->'$.currency' FROM fee_allocations b JOIN fee_accounts r ON r.id=b.account {VISIBLE} AND b.doc->>'$.currency' IS NOT ?2
            LIMIT 1");
        Ok(self
            .query(&sql, &[&encode(&year_grants(scope))?, expected])?
            .pop())
    }
    fn billing_page(
        &self,
        scope: &YearScopes,
        q: &Filter,
        at: Instant,
    ) -> Result<Page<BillingRow>> {
        super::pages::billing(self, scope, q, at)
    }
    fn payment_page(&self, scope: &YearScopes, q: &Filter) -> Result<Page<PaymentRow>> {
        super::pages::payments(self, scope, q)
    }
    fn ledger(&self, scope: &YearScopes) -> Result<Books> {
        let rules = encode(&year_grants(scope))?;
        let joined = |table: &str, order: &str| {
            format!(
                "SELECT b.doc FROM {table} b JOIN fee_accounts r ON r.id=b.account {VISIBLE} ORDER BY {order}"
            )
        };
        Ok(Books {
            accounts: self.query(
                &format!("SELECT r.doc FROM fee_accounts r {VISIBLE} ORDER BY r.id"),
                &[&rules],
            )?,
            payments: self.query(&joined("fee_payments", "b.id"), &[&rules])?,
            entries: self.query(
                &joined("fee_entries", "b.doc->>'$.recordedAt',b.rowid"),
                &[&rules],
            )?,
            allocations: self.query(&joined("fee_allocations", "b.id"), &[&rules])?,
            charges: self.charges(scope)?,
        })
    }
    fn save_charge(&self, v: &Charge) -> Result<()> {
        self.0.execute(
            "INSERT INTO fee_charges(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(v)?],
        )?;
        self.0
            .execute("DELETE FROM dashboard_dues WHERE charge=?", &[&v.id])?;
        let mut remaining = v.remaining();
        for (part, due) in v.dues() {
            let unpaid = due.min(remaining);
            if unpaid == 0 {
                continue;
            }
            self.0.execute("INSERT INTO dashboard_dues(charge,installment,year,student,due,amount,title) VALUES(?,?,?,?,nullif(?,''),?,?)",
                &[&v.id,&part.id,v.academic_year_id.as_str(),v.student_id.as_str(),&part.due_date.map(edaya_school::domain::documents::iso).unwrap_or_default(),&unpaid.to_string(),&v.label])?;
            remaining -= unpaid;
        }
        Ok(())
    }
    fn save_payment(&self, v: &Payment) -> Result<()> {
        self.0.execute("INSERT INTO fee_payments(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])?;
        if v.kind == "receipt" && v.status == "recorded" {
            self.0.execute(
                "INSERT INTO dashboard_receipts(id,year,received,amount) VALUES(?,?,?,?)",
                &[
                    &v.id,
                    v.academic_year_id.as_str(),
                    &edaya_school::domain::documents::iso(v.payment_date),
                    &v.amount.to_string(),
                ],
            )
        } else {
            self.0
                .execute("DELETE FROM dashboard_receipts WHERE id=?", &[&v.id])
        }
    }
    fn has_reference(&self, year: &YearId, reference: &str, id: &str) -> Result<bool> {
        Ok(!self.0.documents("SELECT id AS doc FROM fee_payments WHERE year=? AND doc->>'$.reference'=? AND id<>? LIMIT 1",&[year.as_str(),reference,id])?.is_empty())
    }
    fn append_entry(&self, e: &Entry) -> Result<()> {
        self.0
            .execute("INSERT INTO fee_entries(doc) VALUES(?)", &[&encode(e)?])
    }
    fn reversal(&self, id: &str) -> Result<Option<Allocation>> {
        Ok(self
            .query(
                "SELECT doc FROM fee_allocations WHERE doc->>'$.reversesAllocationId'=?",
                &[id],
            )?
            .pop())
    }
    fn prior_finance(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Outcome>> {
        replay(p, cmd)?.read(self)
    }
    fn commit_finance(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        outcome: &Outcome,
        id: &str,
        at: Instant,
    ) -> Result<()> {
        let receipt = replay(p, cmd)?;
        receipt.write(self, p, outcome, id, at)?;
        if matches!(cmd, Command::Payment(false, _)) {
            receipt.event(self, "payment.recorded", id)?
        }
        Ok(())
    }
    fn automatic_id(&self, fee: &Service, student: &StudentId) -> Result<String> {
        Ok(format!(
            "auto:{}",
            digest(&(&fee.school_id, &fee.academic_year_id, &fee.id, student))?
        ))
    }
    fn fee_revision(&self, f: &Service) -> Result<String> {
        let mut doc = json!({"autoBilling":f.auto_billing,"name":f.name,"category":f.category,"price":f.default_price,"currency":f.currency,"terms":f.billing_terms});
        if let Some(parts) = doc["terms"]["installments"].as_array_mut() {
            for p in parts {
                if let Some(v) = p["percentage"].as_f64()
                    && v.fract() == 0.0
                {
                    p["percentage"] = json!(v as i64)
                }
            }
        }
        digest(&doc)
    }
    fn fee_runs(&self, id: &str) -> Result<Vec<Run>> {
        self.query(
            "SELECT doc FROM fee_runs WHERE fee=? ORDER BY doc->>'$.createdAt' DESC,id DESC",
            &[id],
        )
    }
    fn next_run(&self) -> Result<Option<Run>> {
        // Each status has its own rowid-ordered range. Compare only the
        // two heads, preserving FIFO across both states.
        Ok(self
            .query(
                "WITH heads AS (
                SELECT min(rowid) AS first_id FROM fee_runs WHERE doc->>'$.status'='pending'
                UNION ALL
                SELECT min(rowid) FROM fee_runs WHERE doc->>'$.status'='running'
             )
             SELECT doc FROM fee_runs WHERE rowid=(SELECT min(first_id) FROM heads)",
                &[],
            )?
            .pop())
    }
    fn billing_students(&self, r: &Run) -> Result<Vec<(StudentId, GradeId, Option<String>)>> {
        self.query("SELECT json_array(e.student,c.doc->>'$.gradeLevelId',p.doc->>'$.placementStatusId') AS doc FROM enrollments e JOIN classes c ON e.class=c.id
            LEFT JOIN student_annual_profiles p ON p.student=e.student AND p.year=c.year
            WHERE c.year=?1 AND e.status='active' AND e.student>?2 AND (?3='' OR e.student=?3) ORDER BY e.student LIMIT 25",
            &[r.academic_year_id.as_str(),&r.cursor,r.student_id.as_ref().map_or("",StudentId::as_str)])
    }
    fn status_options(&self) -> Result<Vec<StatusOption>> {
        self.query("SELECT json_object('id',id,'label',doc->>'$.name','isActive',json(doc->'$.isActive')) AS doc FROM placement_statuses ORDER BY id",&[])
    }
}
