use super::*;
use crate::domain::operators::accounts::*;

impl<R: Administration> Platform<'_, R> {
    pub fn operators(&self) -> Result<Vec<Operator>> {
        self.access.require(&["PLATFORM_USER_READ"])?;
        self.repo.operators()
    }

    pub fn deactivate(
        &self,
        id: ActorId,
        request_id: String,
        revision: u32,
        reason: String,
        now: Instant,
    ) -> Result<Changed> {
        if revision == 0 {
            return Err(Error::Invalid("Invalid deactivation request"));
        }
        self.access.require(&["PLATFORM_USER_MANAGE"])?;
        let user = self
            .repo
            .operators()?
            .into_iter()
            .find(|o| o.id == id)
            .ok_or_else(|| {
                Error::Conflict("PLATFORM_USER_NOT_FOUND", "Operator unavailable".into())
            })?;
        self.change(
            Change::Operator(OperatorCommand {
                id,
                request_id,
                revision,
                reason,
                permissions: user.permissions,
                active: false,
            }),
            now,
        )
    }

    pub fn operator_request(&self, mut q: CreateOperator) -> Result<Prepared> {
        crate::domain::operators::validate_permissions(&q.permissions)?;
        self.access.require(&["PLATFORM_USER_MANAGE"])?;
        let mut lookup = Inspect {
            request_id: q.request_id,
            email: q.email.trim().into(),
        };
        lookup.validate()?;
        q.request_id = lookup.request_id;
        q.email = lookup.email;
        if q.permissions.is_empty() {
            return Err(Error::Invalid("Operator permissions required"));
        }
        Ok(Prepared::Create(q))
    }

    pub fn finish_operator(
        &self,
        q: CreateOperator,
        identity: Option<Diagnostics>,
        now: Instant,
    ) -> Result<Operator> {
        self.access.require(&["PLATFORM_USER_MANAGE"])?;
        crate::domain::operators::validate_permissions(&q.permissions)?;
        let identity = identity
            .filter(|row| row.status == "active" && row.email == q.email.to_lowercase())
            .ok_or_else(|| {
                Error::Conflict(
                    "PLATFORM_IDENTITY_REQUIRED",
                    "Create an identity before granting operator access".into(),
                )
            })?;
        let caller = self.me();
        if let Some(row) = self.repo.previous_operator(&caller.subject_id, &q)? {
            return Ok(row);
        }
        let mut permissions = Vec::new();
        for action in &q.permissions {
            if !self.access.has(action) {
                return Err(Error::Forbidden);
            }
            if !permissions.contains(action) {
                permissions.push(action.clone())
            }
        }
        if self.repo.operator(&identity.subject_id)?.is_some() {
            return Err(Error::Conflict(
                "PLATFORM_USER_SUBJECT_CONFLICT",
                "A platform user already exists for this identity".into(),
            ));
        }
        if self
            .repo
            .operators()?
            .iter()
            .any(|m| m.email.eq_ignore_ascii_case(&identity.email))
        {
            return Err(Error::Conflict(
                "PLATFORM_USER_EMAIL_CONFLICT",
                "A platform user already exists for this email".into(),
            ));
        }
        let row = Operator {
            id: self.repo.new_operator_id()?,
            subject_id: identity.subject_id,
            email: identity.email,
            permissions,
            is_active: true,
            revision: 1,
            created_by_subject_id: caller.subject_id.clone(),
            created_at: now,
            updated_at: now,
        };
        self.repo.create_operator(caller, &q, &row)?;
        Ok(row)
    }

    pub fn inspect_account(&self, mut q: Inspect) -> Result<Prepared> {
        self.access.require(&["PLATFORM_ACCOUNT_READ"])?;
        q.validate()?;
        Ok(match self.repo.prior_lookup(&self.me().subject_id, &q)? {
            Some(prior) => Prepared::Completed(prior),
            None => Prepared::Lookup(q),
        })
    }

    pub fn finish_account(
        &self,
        mut q: Inspect,
        result: Option<Diagnostics>,
        now: Instant,
    ) -> Result<Option<Diagnostics>> {
        self.access.require(&["PLATFORM_ACCOUNT_READ"])?;
        q.validate()?;
        if let Some(prior) = self.repo.prior_lookup(&self.me().subject_id, &q)? {
            return Ok(prior);
        }
        if result
            .as_ref()
            .is_some_and(|r| r.email != q.email.to_lowercase())
        {
            return Err(Error::Storage);
        }
        self.repo
            .finish_lookup(&self.me().subject_id, &q, &result, now)?;
        Ok(result)
    }

    pub fn revoke_account(&self, mut q: Revoke) -> Result<Prepared> {
        self.access.require(&["PLATFORM_ACCOUNT_SESSIONS_REVOKE"])?;
        q.validate()?;
        Ok(Prepared::Revoke {
            command: q,
            operator: self.me().subject_id.clone(),
        })
    }
}

/// None means Platform already knows MFA is required. Otherwise the listed
/// schools need to confirm whether this account has elevated staff access.
pub fn privilege_check(
    repo: &(impl Administration + crate::ports::tenants::Directory),
    subject: &SubjectId,
) -> Result<Option<Vec<SchoolId>>> {
    if repo.operator(subject)?.is_some_and(|o| o.is_active) || repo.owns_school(subject)? {
        return Ok(None);
    }
    Ok(Some(repo.candidates(subject)?))
}
