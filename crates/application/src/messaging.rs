use edaya_school::domain::{
    Error, SchoolId, SubjectId,
    communications::{Method as Channel, Methods},
    notifications::messaging::*,
};
pub trait Messaging {
    type Error: From<Error>;
    /// The account, its school's phone methods, and what applies until it saves preferences.
    async fn scope(&self) -> Result<(Account, Methods, Settings), Self::Error>;
    async fn primary(&self, account: &Account) -> Result<Primary, Self::Error>;
    async fn reserve(&self, account: &Account, start: &Start) -> Result<bool, Self::Error>;
    async fn apply(&self, operation: Operation) -> Result<Outcome, Self::Error>;
    async fn deliver(&self, challenge: &Challenge) -> Result<(), Self::Error>;
}
pub enum Status {
    Rejected,
    Preferences(Preferences),
    Pending(String),
}
pub async fn execute<H: Messaging>(
    host: &H,
    subject: &SubjectId,
    school: &SchoolId,
    mut action: Action,
) -> Result<Status, H::Error> {
    let (account, methods, initial) = host.scope().await?;
    if &account.subject_id != subject || &account.school_id != school {
        return Err(Error::Forbidden.into());
    }
    let mut primary = if matches!(action, Action::Start(_)) {
        Primary::default()
    } else {
        host.primary(&account).await?
    };
    let channel = |m| match m {
        Channel::Sms => Method::Sms,
        Channel::Whatsapp => Method::Whatsapp,
    };
    primary.methods = methods.allowed.into_iter().map(channel).collect();
    primary.default_method = methods.default.map(channel);
    if let Action::Start(start) = &mut action {
        start.normalize()?;
        if !host.reserve(&account, start).await? {
            return Err(Error::Conflict(
                "rate_limited",
                "Please wait before requesting another code".into(),
            )
            .into());
        }
    }
    match host
        .apply(Operation {
            account,
            primary,
            initial,
            action,
        })
        .await?
    {
        Outcome::Rejected => Ok(Status::Rejected),
        Outcome::Preferences(p) => Ok(Status::Preferences(p)),
        Outcome::Pending(q) => {
            host.deliver(&q).await?;
            Ok(Status::Pending(q.challenge))
        }
    }
}

use std::collections::BTreeMap;

/// One nonce can be present in both ledgers. Apply the hourly limit and
/// cooldown to their union before staging either update.
pub struct ContactWindow {
    now: i64,
    nonce: String,
    prior: BTreeMap<String, i64>,
}
impl ContactWindow {
    pub fn new(now: i64, nonce: String) -> Self {
        Self {
            now,
            nonce,
            prior: BTreeMap::new(),
        }
    }
    pub fn stage(&mut self, mut history: BTreeMap<String, i64>) -> (BTreeMap<String, i64>, i64) {
        const HOUR: i64 = 3_600_000;
        history.retain(|_, at| *at > self.now - HOUR);
        self.prior.extend(history.clone());
        history.insert(self.nonce.clone(), self.now);
        (history, self.now + HOUR)
    }
    pub fn allowed(&self) -> bool {
        self.prior.len() < 5 && self.prior.values().all(|at| *at < self.now - 60_000)
    }
}
