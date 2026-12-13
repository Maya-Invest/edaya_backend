use crate::domain::{
    ActorId, Instant, Operator, Result, SubjectId,
    operators::accounts::{CreateOperator, Diagnostics, Event, Inspect},
};

pub trait Operators {
    fn operator(&self, subject: &SubjectId) -> Result<Option<Operator>>;
    fn operators(&self) -> Result<Vec<Operator>>;
    fn log_attempt(
        &self,
        subject: &SubjectId,
        action: &str,
        denied: bool,
        now: Instant,
    ) -> Result<()>;
}

pub trait Ledger {
    fn owns_school(&self, subject: &SubjectId) -> Result<bool>;
    fn new_operator_id(&self) -> Result<ActorId>;
    fn previous_operator(&self, actor: &SubjectId, q: &CreateOperator) -> Result<Option<Operator>>;
    fn create_operator(
        &self,
        actor: &Operator,
        q: &CreateOperator,
        result: &Operator,
    ) -> Result<()>;
    fn prior_lookup(&self, subject: &SubjectId, q: &Inspect)
    -> Result<Option<Option<Diagnostics>>>;
    fn finish_lookup(
        &self,
        subject: &SubjectId,
        q: &Inspect,
        result: &Option<Diagnostics>,
        at: Instant,
    ) -> Result<()>;
    fn project_revocation(&self, event: &Event) -> Result<()>;
}
