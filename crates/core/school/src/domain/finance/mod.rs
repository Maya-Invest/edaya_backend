//! Integer amounts in the school's currency. The public API accepts JavaScript numbers.
//! Limit all intermediate balances to exact integers in that representation.

use crate::domain::*;

mod amounts;
mod charges;
mod ledger;
mod statements;
mod subscriptions;
mod transactions;

use amounts::nullable;

pub use amounts::{MAX_AMOUNT, amount, clean, fail, sum};
pub use statements::{FamilyPage, Filter, Outcome, Retry, Run, Scope, StatusOption};
pub use subscriptions::{
    Action, Agreement, Automatic, Automation, Change, Enroll, Part, Plan, Service, ServiceEdit,
    Subscription, Terms, Withdraw,
};
pub use transactions::{
    Account, Allocation, AllocationPlan, Apply, Charge, Entry, Installment, Line, Payment, Preview,
    Record, Reduction, ReverseAllocation, ReversePayment, Target,
};
