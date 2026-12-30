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
use std::collections::HashMap;

mod billing;
mod ledger;
mod pages;
mod payments;
#[cfg(feature = "query-cost")]
pub mod profile;
mod reads;
mod subscriptions;
pub mod views;

use ledger::{
    ALLOCATE, CANCEL, MANAGE, READ, RECORD, REVERSE, charge, currency, finish, get,
    required_request, subscription,
};

pub use billing::*;
pub(crate) use ledger::agreement;
pub use pages::*;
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
    let mut accounts = Vec::with_capacity(b.accounts.len());
    let mut charges = Vec::with_capacity(b.charges.len());
    let mut balanced = true;
    let mut balances = b
        .accounts
        .iter()
        .map(|a| (&a.id, 0i128))
        .collect::<HashMap<_, _>>();
    for entry in &b.entries {
        #[cfg(feature = "query-cost")]
        profile::entry();
        if let Some(total) = balances.get_mut(&entry.account_id) {
            *total += entry.signed_amount();
        }
    }
    for row in &b.accounts {
        let actual = i64::try_from(balances[&row.id]).map_err(|_| Error::Storage)?;
        let difference = row.available_balance - actual;
        balanced &= difference == 0;
        accounts.push(Difference {
            row,
            actual,
            difference,
        });
    }
    drop(balances);

    // Charge visibility can be narrower than ledger access. Only validate
    // amounts against charges included in this reconciliation.
    let mut settlements = b
        .charges
        .iter()
        .map(|c| (&c.id, 0i64))
        .collect::<HashMap<_, _>>();
    for allocation in Allocation::active(&b.allocations) {
        #[cfg(feature = "query-cost")]
        profile::allocation();
        if let Some(total) = settlements.get_mut(&allocation.charge_id) {
            *total = sum([*total, allocation.amount])?;
        }
    }
    for row in &b.charges {
        let actual = settlements[&row.id];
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
