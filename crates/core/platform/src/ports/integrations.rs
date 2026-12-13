use crate::domain::{
    Instant, JobsFilter, Operator, Result, SchoolId,
    integrations::{Access, Client, Command as IntegrationCommand, Key},
};

pub trait Integrations {
    fn integrations(&self, q: &JobsFilter) -> Result<Vec<Client>>;
    fn integration(&self, id: &str) -> Result<Option<Client>>;
    fn used(&self, school: &SchoolId, name: &str, at: Instant) -> Result<bool>;
    fn new_integration_id(&self) -> String;
    fn replay_integration(
        &self,
        admin: &Operator,
        q: &IntegrationCommand,
    ) -> Result<Option<Client>>;
    fn record_integration(
        &self,
        admin: &Operator,
        q: &IntegrationCommand,
        row: &Client,
        key_digest: Option<&str>,
        now: Instant,
    ) -> Result<()>;
}

pub trait Credentials {
    fn issue(&self) -> Result<Key>;
    fn access(&self, permission: &str) -> Result<Option<Access>>;
}
