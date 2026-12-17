//! Commands for one school's service catalog and student-year ledger.
//! The repository and replay journal participate in the same transaction.

use crate::{
    domain::{
        access::authorization::Actor,
        finance::{Enroll, Scope, *},
        *,
    },
    ports::{
        finance::{Books, Command, Finance},
        read_models::YearScopes,
    },
    services::people::require_student_in_year as access,
};

mod billing;
mod ledger;
mod payments;
mod reads;
mod subscriptions;
pub mod views;

use ledger::{
    ALLOCATE, CANCEL, MANAGE, READ, RECORD, REVERSE, charge, currency, finish, get,
    required_request, subscription,
};

pub use billing::*;
pub(crate) use ledger::agreement;
pub use payments::*;
pub use reads::*;
pub use subscriptions::{edit, enroll, materialize, reduce, withdraw};

/// Positive differences mean the projection exceeds its backing ledger.
pub struct Difference<'a, T> {
    pub row: &'a T,
    pub actual: i64,
    pub difference: i64,
}
pub struct Reconciliation<'a> {
    pub accounts: Vec<Difference<'a, Account>>,
    pub charges: Vec<Difference<'a, Charge>>,
    pub balanced: bool,
}
pub fn reconcile(b: &Books) -> Result<Reconciliation<'_>> {
    let mut accounts = Vec::new();
    let mut charges = Vec::new();
    let mut balanced = true;
    for row in &b.accounts {
        let entries = b
            .entries
            .iter()
            .filter(|e| e.account_id == row.id)
            .cloned()
            .collect::<Vec<_>>();
        let actual = Entry::balance(&entries)?;
        let difference = row.available_balance - actual;
        balanced &= difference == 0;
        accounts.push(Difference {
            row,
            actual,
            difference,
        });
    }
    let active = Allocation::active(&b.allocations);
    for row in &b.charges {
        let actual = sum(active
            .iter()
            .filter(|v| v.charge_id == row.id)
            .map(|v| v.amount))?;
        let difference = row.allocated_amount - actual;
        balanced &= difference == 0;
        charges.push(Difference {
            row,
            actual,
            difference,
        });
    }
    Ok(Reconciliation {
        accounts,
        charges,
        balanced,
    })
}
