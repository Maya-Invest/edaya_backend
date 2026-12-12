use crate::platform::{Administration, Platform};
use edaya_domain::{
    integration::*,
    platform::{JobsFilter, Operator},
    *,
};

pub trait Integrations {
    fn integrations(&self, q: &JobsFilter) -> Result<Vec<Client>>;
    fn integration(&self, id: &str) -> Result<Option<Client>>;
    fn used(&self, school: &SchoolId, name: &str, at: Instant) -> Result<bool>;
    fn new_integration_id(&self) -> String;
    fn replay_integration(&self, admin: &Operator, q: &Command) -> Result<Option<Client>>;
    fn record_integration(
        &self,
        admin: &Operator,
        q: &Command,
        row: &Client,
        key_digest: Option<&str>,
        now: Instant,
    ) -> Result<()>;
}
pub trait Credentials {
    fn issue(&self) -> Result<Key>;
    fn access(&self, permission: &str) -> Result<Option<Access>>;
}

fn scopes(
    source: &impl Credentials,
    access: Access,
    values: &[String],
    expiry: Option<Instant>,
    now: Instant,
) -> Result<Vec<String>> {
    let mut unique = Vec::new();
    for s in values {
        let level = source.access(s)?;
        if !edaya_authorization::integration_allows(access, level) {
            return Err(Error::Forbidden);
        }
        if !unique.contains(s) {
            unique.push(s.clone())
        }
    }
    if expiry.is_some_and(|at| at <= now) {
        return Err(Error::Conflict(
            "S2S_EXPIRY_INVALID",
            "Choose a future expiration".into(),
        ));
    }
    Ok(unique)
}
impl<R: Administration> Platform<'_, R> {
    pub fn integrations(&self, q: &JobsFilter, now: Instant) -> Result<Vec<Client>> {
        self.access.require(&["S2S_CLIENT_READ"])?;
        q.validate()?;
        let mut rows = self.repo.integrations(q)?;
        for r in &mut rows {
            r.refresh(now)
        }
        Ok(rows)
    }
    fn current_integration(&self, id: &str, revision: u32, now: Instant) -> Result<Client> {
        let mut row = self.repo.integration(id)?.ok_or_else(|| {
            Error::Conflict("S2S_CLIENT_NOT_FOUND", "Integration unavailable".into())
        })?;
        row.check(revision)?;
        row.refresh(now);
        Ok(row)
    }
    pub fn manage_integration(
        &self,
        mut command: Command,
        source: &impl Credentials,
        now: Instant,
    ) -> Result<ResultRow> {
        self.access.require(&["S2S_CLIENT_MANAGE"])?;
        command.validate()?;
        if let Some(row) = self.repo.replay_integration(self.me(), &command)? {
            return Ok(ResultRow { row, key: None });
        }
        let mut row = match &command {
            Command::Create(q) => {
                unmanaged(&q.client_id)?;
                let actions = scopes(source, q.access_class, &q.action_scopes, q.expires_at, now)?;
                let school = self.repo.tenant(&q.school_id)?.ok_or(Error::Forbidden)?;
                if !school.policy.active {
                    return Err(Error::Conflict(
                        "SCHOOL_SUSPENDED",
                        "School access is suspended".into(),
                    ));
                }
                if self.repo.used(&q.school_id, &q.client_id, now)? {
                    return Err(Error::Conflict(
                        "S2S_CLIENT_ID_CONFLICT",
                        "An active integration already uses this identifier".into(),
                    ));
                }
                Client {
                    id: self.repo.new_integration_id(),
                    school_id: q.school_id.clone(),
                    client_id: q.client_id.clone(),
                    access_class: q.access_class,
                    action_scopes: actions,
                    revision: 1,
                    key_prefix: String::new(),
                    created_by_subject_id: self.me().subject_id.clone(),
                    created_at: now,
                    expires_at: q.expires_at,
                    revoked_at: None,
                    last_used_at: None,
                    last_failure_at: None,
                    request_count: 0,
                    failure_count: 0,
                    is_active: true,
                    spark_managed: false,
                }
            }
            Command::Edit(q) => {
                let actions = scopes(source, q.access_class, &q.action_scopes, q.expires_at, now)?;
                let mut row = self.current_integration(&q.id, q.revision, now)?;
                if row.revoked_at.is_some() {
                    return Err(Error::Conflict(
                        "S2S_CLIENT_REVOKED",
                        "Revoked keys cannot be reactivated".into(),
                    ));
                }
                row.revision += 1;
                row.action_scopes = actions;
                row.access_class = q.access_class;
                row.expires_at = q.expires_at;
                row
            }
            Command::Revoke(q) => {
                let mut row = self.current_integration(&q.id, q.revision, now)?;
                row.revoked_at.get_or_insert(now);
                row.revision += 1;
                row
            }
            Command::Rotate(q) => {
                let mut row = self.current_integration(&q.id, q.revision, now)?;
                if !row.is_active {
                    return Err(Error::Conflict(
                        "S2S_CLIENT_INACTIVE",
                        "Only an active integration can rotate its key".into(),
                    ));
                }
                row.revision += 1;
                row
            }
        };
        row.refresh(now);
        let key = if command.secret() {
            let key = source.issue()?;
            row.key_prefix = key.prefix.clone();
            Some(key)
        } else {
            None
        };
        self.repo.record_integration(
            self.me(),
            &command,
            &row,
            key.as_ref().map(|k| k.digest.as_str()),
            now,
        )?;
        Ok(ResultRow {
            row,
            key: key.map(|k| k.plaintext),
        })
    }
}
