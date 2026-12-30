//! Device preferences, notification scheduling, dispatch and delivery.
use crate::{
    domain::{
        communications::conversation::Thread,
        notifications::{
            delivery::{Delivery, Message, Preview},
            dispatch::{Candidate, Device, Scope},
            messaging::{Account, Challenge, Confirm, Installation, Medium, Settings, Start},
        },
        people::family::{Guardian, GuardianLink},
        *,
    },
    ports::{
        access::Profiles,
        communications::{Communications, Threads},
        documents::Documents,
        people::Registry,
    },
};

pub trait Devices: Profiles {
    fn install(
        &self,
        p: &Profile,
        device: &Installation,
        token: Option<&str>,
        now: Instant,
    ) -> Result<()>;
}

pub trait Messaging {
    fn preferences(&self, account: &Account) -> Result<Option<Settings>>;
    fn save_preferences(&self, account: &Account, settings: &Settings) -> Result<()>;
    fn reserve(&self, account: &Account, input: Start, now: Instant) -> Result<Option<Challenge>>;
    fn confirm(
        &self,
        account: &Account,
        input: Confirm,
        now: Instant,
    ) -> Result<Option<(Medium, String)>>;
}

pub type Event = (String, String, String);

pub trait Notifications:
    Communications
    + Documents
    + Threads
    + crate::ports::feedback::Feedback
    + crate::ports::school_life::SchoolLife
{
    fn cancel_scheduled(&self, key: &str) -> Result<()>;
    fn reschedule(&self, key: &str, ids: &[String], at: Instant) -> Result<()>;
    fn pending_notices(&self) -> Result<Vec<Event>>;
    fn consumed(&self, event: &Event, now: Instant) -> Result<()>;
    fn contacts_for(&self, students: &[StudentId]) -> Result<Vec<(GuardianLink, Guardian)>>;
    fn conversation_by_id(&self, id: &str) -> Result<Option<Thread>>;
}

pub use edaya_kernel::delivery::inspection::{DeliveryLookup, InspectionStore};

/// A reservation or completion updates the channel trail and its dispatch deadline together.
pub trait DeliveryAttempts: DeliveryLookup {
    fn persist_attempt(&self, item: &Delivery, next: Option<Instant>) -> Result<()>;
}

/// Transport receipts must preserve active leases, attempt counts and retry deadlines.
pub trait DeliveryReceipts: DeliveryLookup {
    fn persist_receipt(&self, item: &Delivery) -> Result<()>;
}

pub trait Queue: Notifications + DeliveryAttempts {
    fn next_delivery(&self) -> Result<Option<Candidate>>;
    fn dispatch_scope(&self, id: &str, version: u32, at: Instant) -> Result<Option<Scope>>;
    fn devices(&self, account: &Account) -> Result<Vec<Device>>;
}

pub struct InboxPage {
    pub items: Vec<Preview>,
    pub unread_count: u64,
    pub more: bool,
}

pub trait Deliveries: InspectionStore + Registry {
    fn messages(&self, school: &SchoolId, personal: Option<&Profile>) -> Result<Vec<Message>>;
    fn inbox(
        &self,
        p: &Profile,
        limit: u32,
        cursor: Option<(Instant, String)>,
    ) -> Result<InboxPage>;
    fn update_delivery(&self, message: &Message) -> Result<()>;
}
