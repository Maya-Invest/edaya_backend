use crate::domain::{
    ActorId, Instant, Result, SchoolId, SubjectId,
    support::{AccessGrant, Case, Change as SupportChange, Command as SupportCommand, Filter},
};

pub trait Cases {
    fn ticket(&self, id: &str) -> Result<Option<Case>>;
    fn tickets(&self, school: Option<&SchoolId>, q: &Filter) -> Result<Vec<Case>>;
    fn grants(&self, school: Option<&SchoolId>, q: &Filter) -> Result<Vec<AccessGrant>>;
    fn grant(&self, id: &str) -> Result<Option<AccessGrant>>;
    fn support_id(&self) -> String;
    fn support_replay(
        &self,
        subject: &SubjectId,
        input: &SupportCommand,
    ) -> Result<Option<SupportChange>>;
    fn save_support(
        &self,
        subject: &SubjectId,
        actor: &ActorId,
        cmd: &SupportCommand,
        result: &SupportChange,
        now: Instant,
    ) -> Result<()>;
}
