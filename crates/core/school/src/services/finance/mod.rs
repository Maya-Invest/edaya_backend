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

use ledger::{
    ALLOCATE, CANCEL, MANAGE, READ, RECORD, REVERSE, charge, currency, finish, get,
    required_request, subscription,
};

pub use billing::*;
pub(crate) use ledger::agreement;
pub use payments::*;
pub use reads::*;
pub use subscriptions::{edit, enroll, materialize, reduce, withdraw};
