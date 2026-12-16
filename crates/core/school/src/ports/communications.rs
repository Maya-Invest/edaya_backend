//! Announcements, conversations and communication settings.
use crate::domain::notifications::dispatch;
use crate::{
    domain::{
        ActorId, ClassId, Instant, Profile, Result, StudentId, YearId,
        communications::{
            Announcement, Locale, Recipient, Settings, Target,
            conversation::{
                AssignmentContact, Command, Contact, Live, Note, Query, Read, Scope, Thread, Totals,
            },
        },
        notifications::{delivery::Message, messaging::Account},
        *,
    },
    ports::{
        notifications::Deliveries,
        people::{Registry, StaffWrites},
    },
};

pub trait Communications: Deliveries + StaffWrites {
    fn preferred_locale(&self, subject: &SubjectId) -> Result<Option<Locale>>;
    fn uses_locale(&self, locale: Locale) -> Result<bool>;
    fn templates(&self) -> Result<Settings>;
    fn save_templates(&self, v: &Settings) -> Result<()>;
    /// None requests the staff catalog. An empty selection returns no rows.
    fn announcements(&self, ids: Option<&[&str]>) -> Result<Vec<Announcement>>;
    fn announcement(&self, id: &str) -> Result<Option<Announcement>>;
    fn write_announcement(&self, v: &Announcement) -> Result<()>;
    fn remove_announcement(&self, id: &str) -> Result<()>;
    fn has_messages(&self, id: &str) -> Result<bool>;
    fn targets(&self, id: Option<&str>) -> Result<Vec<Target>>;
    fn target(&self, id: &str) -> Result<Option<Target>>;
    fn save_target(&self, v: &Target) -> Result<()>;
    fn remove_target(&self, id: &str) -> Result<()>;
    fn recipients_with_locales(
        &self,
        id: &str,
        year: Option<&YearId>,
        now: Instant,
    ) -> Result<Vec<(Recipient, Option<Locale>)>>;
    /// Recheck the current audience immediately before dispatching a queued copy.
    fn is_recipient(
        &self,
        id: &str,
        year: Option<&YearId>,
        now: Instant,
        account: &Account,
    ) -> Result<bool>;
    fn personal_targets(
        &self,
        p: &Profile,
        y: Option<&YearId>,
        now: Instant,
    ) -> Result<Vec<Target>>;
    fn enqueue(&self, v: &Message, context: &dispatch::Context) -> Result<()>;
}

pub trait Threads: Registry {
    fn new_thread_id(&self) -> String {
        self.generate_id()
    }
    fn family_active(&self, guardian: &ActorId, student: Option<&StudentId>) -> Result<bool>;
    fn family_contacts(&self, student: &StudentId) -> Result<Vec<Contact>>;
    fn teaching_contacts(
        &self,
        student: &StudentId,
        year: Option<&YearId>,
        class: Option<&ClassId>,
        teacher: Option<&ActorId>,
        now: Instant,
    ) -> Result<Vec<AssignmentContact>>;
    fn thread_totals(&self, scope: &Scope<'_>, q: &Query) -> Result<Totals>;
    fn threads(&self, scope: &Scope<'_>, q: &Query) -> Result<Vec<Live>>;
    fn thread(&self, scope: &Scope<'_>, id: &str) -> Result<Option<Live>>;
    fn notes(&self, id: &str, before: Option<u32>, limit: u32) -> Result<Vec<Note>>;
    fn mark(&self, p: &Profile, read: &Read) -> Result<()>;
    fn replay(&self, p: &Profile, cmd: &Command) -> Result<Option<String>>;
    fn commit(&self, p: &Profile, cmd: &Command, row: &Thread, note: Option<&Note>) -> Result<()>;
}
