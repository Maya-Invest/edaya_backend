use crate::domain::{
    Change, Changed, Instant, Operator, PreferenceChange, PreferenceView, Result, SystemSettings,
    Tenant, support,
};

pub trait Policies {
    fn preference_replay(
        &self,
        m: &support::Manager,
        c: &PreferenceChange,
    ) -> Result<Option<PreferenceView>>;
    fn save_preferences(
        &self,
        m: &support::Manager,
        c: &PreferenceChange,
        t: &Tenant,
        v: &PreferenceView,
        at: Instant,
    ) -> Result<()>;
    fn previous_change(&self, caller: &Operator, input: &Change) -> Result<Option<Changed>>;
    fn commit_change(
        &self,
        caller: &Operator,
        input: &Change,
        output: &Changed,
        now: Instant,
    ) -> Result<()>;
    fn settings(&self) -> Result<SystemSettings>;
}
