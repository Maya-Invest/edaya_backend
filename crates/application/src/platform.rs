use chrono::{Days, NaiveDate, NaiveTime};
use edaya_authorization::PlatformAccess;
use edaya_domain::{platform::*, *};

pub trait Administration:
    crate::delivery::InspectionStore
    + crate::accounts::Ledger
    + crate::integration::Integrations
    + crate::support::Cases
    + crate::invitation::InvitationStore
    + crate::claims::Claims
{
    fn audit_delivery(
        &self,
        user: &Operator,
        at: Instant,
        read: crate::delivery::Audit<'_>,
        count: usize,
    ) -> Result<()>;
    fn job(&self, id: &str) -> Result<Option<Job>>;
    fn diagnostics(&self, filter: &JobsFilter) -> Result<Vec<Job>>;
    fn activity(&self, filter: &AuditFilter) -> Result<Vec<Activity>>;
    fn log_attempt(
        &self,
        subject: &SubjectId,
        action: &str,
        denied: bool,
        now: Instant,
    ) -> Result<()>;
    fn tenant(&self, id: &SchoolId) -> Result<Option<Tenant>>;
    fn organization(&self, id: &str) -> Result<Option<Organization>>;
    fn has_schools(&self, id: &str) -> Result<bool>;
    fn operator(&self, subject: &SubjectId) -> Result<Option<Operator>>;
    fn operators(&self) -> Result<Vec<Operator>>;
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
    fn directory(&self, q: &DirectoryQuery) -> Result<(Vec<Tenant>, u64)>;
    fn organizations(&self, q: &OrganizationQuery) -> Result<Vec<Organization>>;
    fn usage(&self, today: NaiveDate) -> Result<Usage>;
    fn conversions(&self, from: Instant, to: Instant) -> Result<Conversions>;
    fn suspended(&self) -> Result<u64>;
    fn jobs(&self) -> Result<u64>;
    fn support(&self) -> Result<u64>;
    fn deliveries(&self, from: Instant, to: Instant) -> Result<Vec<(NaiveDate, DeliveryCount)>>;
    fn audit_inspection(
        &self,
        user: &Operator,
        from: Instant,
        to: Instant,
        count: u64,
    ) -> Result<()>;
}

pub struct Platform<'a, R> {
    pub(crate) repo: &'a R,
    pub(crate) access: PlatformAccess,
}
pub struct Attention {
    pub jobs: Option<u64>,
    pub support: Option<u64>,
    pub schools: Option<u64>,
}
pub struct Metrics {
    pub usage: Usage,
    pub from: Instant,
    pub cohort: Conversions,
}
pub struct Trend {
    pub from: Instant,
    pub daily: Vec<(NaiveDate, DeliveryCount)>,
}
pub struct SchoolPage {
    pub rows: Vec<(Tenant, Effective, Option<Organization>)>,
    pub total: u64,
}

fn first_day(now: Instant, days: u64) -> Result<Instant> {
    Ok(now
        .date_naive()
        .checked_sub_days(Days::new(days - 1))
        .ok_or(Error::Invalid("Invalid date"))?
        .and_time(NaiveTime::MIN)
        .and_utc())
}

impl<'a, R: Administration> Platform<'a, R> {
    pub fn open(repo: &'a R, principal: &Principal) -> Result<Self> {
        let user = repo
            .operator(&principal.subject)?
            .ok_or(Error::Unauthorized)?;
        Ok(Self {
            repo,
            access: PlatformAccess::bind(principal, user)?,
        })
    }
    pub fn me(&self) -> &Operator {
        self.access.operator()
    }
    pub fn attention(&self) -> Result<Attention> {
        self.access.require(&[
            "PLATFORM_OPERATIONS_READ",
            "PLATFORM_SUPPORT_READ",
            "PLATFORM_SCHOOL_READ",
        ])?;
        Ok(Attention {
            jobs: self
                .access
                .has("PLATFORM_OPERATIONS_READ")
                .then(|| self.repo.jobs())
                .transpose()?,
            support: self
                .access
                .has("PLATFORM_SUPPORT_READ")
                .then(|| self.repo.support())
                .transpose()?,
            schools: self
                .access
                .has("PLATFORM_SCHOOL_READ")
                .then(|| self.repo.suspended())
                .transpose()?,
        })
    }
    pub fn metrics(&self, now: Instant) -> Result<Metrics> {
        self.access.require(&["PLATFORM_ANALYTICS_READ"])?;
        let from = first_day(now, 30)?;
        Ok(Metrics {
            usage: self.repo.usage(now.date_naive())?,
            from,
            cohort: self.repo.conversions(from, now)?,
        })
    }
    pub fn trend(&self, now: Instant, days: u64) -> Result<Trend> {
        self.access.require(&["PLATFORM_NOTIFICATION_LOG_READ"])?;
        if !matches!(days, 7 | 30) {
            return Err(Error::Invalid("Invalid delivery window"));
        }
        let from = first_day(now, days)?;
        let mut counts = self
            .repo
            .deliveries(from, now)?
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>();
        let mut daily = vec![];
        let mut total = 0;
        for i in 0..days {
            let date = from.date_naive() + Days::new(i);
            let count = counts.remove(&date).unwrap_or_default();
            total += count.total;
            daily.push((date, count))
        }
        self.repo.audit_inspection(self.me(), from, now, total)?;
        Ok(Trend { from, daily })
    }
    pub fn lookup(&self, q: &DirectoryQuery) -> Result<(Vec<Tenant>, u64)> {
        self.access.require(&[
            "PLATFORM_SCHOOL_READ",
            "PLATFORM_OPERATIONS_READ",
            "PLATFORM_AUDIT_READ",
            "PLATFORM_NOTIFICATION_LOG_READ",
            "PLATFORM_SUPPORT_MANAGE",
            "S2S_CLIENT_READ",
            "S2S_CLIENT_MANAGE",
        ])?;
        self.repo.directory(q)
    }
    pub fn organizations(&self, q: &OrganizationQuery) -> Result<Vec<Organization>> {
        self.access.require(&["PLATFORM_ORGANIZATION_READ"])?;
        self.repo.organizations(q)
    }
    pub fn schools(&self, q: &DirectoryQuery, labels: bool) -> Result<SchoolPage> {
        self.access.require(&["PLATFORM_SCHOOL_READ"])?;
        if labels {
            self.access.require(&["PLATFORM_ORGANIZATION_READ"])?;
        }
        let (items, total) = self.repo.directory(q)?;
        let settings = self.repo.settings()?;
        let ids: Vec<_> = items
            .iter()
            .filter_map(|t| t.policy.organization_id.clone())
            .collect();
        let orgs = if labels && !ids.is_empty() {
            self.organizations(&OrganizationQuery {
                limit: ids.len() as u32,
                offset: 0,
                search: None,
                ids: Some(ids),
            })?
        } else {
            vec![]
        };
        let rows = items
            .into_iter()
            .map(|tenant| {
                let org = orgs
                    .iter()
                    .find(|o| Some(&o.id) == tenant.policy.organization_id.as_ref())
                    .cloned();
                let effective = tenant.effective(&settings);
                (tenant, effective, org)
            })
            .collect();
        Ok(SchoolPage { rows, total })
    }
}
impl<R: Administration> Platform<'_, R> {
    pub fn notification_list(&self, q: delivery::Filter, now: Instant) -> Result<delivery::Page> {
        self.access.require(&["PLATFORM_NOTIFICATION_LOG_READ"])?;
        let page = crate::delivery::list(self.repo, &q)?;
        self.repo.audit_delivery(
            self.me(),
            now,
            crate::delivery::Audit::Page(&q),
            page.items.len(),
        )?;
        Ok(page)
    }
    pub fn notification_detail(
        &self,
        q: delivery::Lookup,
        now: Instant,
    ) -> Result<delivery::Inspection> {
        self.access.require(&["PLATFORM_NOTIFICATION_LOG_READ"])?;
        let item = crate::delivery::detail(self.repo, &q)?.inspect(false);
        self.repo.audit_delivery(
            self.me(),
            now,
            crate::delivery::Audit::Detail(&item.delivery),
            1,
        )?;
        Ok(item)
    }
    pub fn operations(&self, q: JobsFilter) -> Result<Vec<Job>> {
        self.access.require(&["PLATFORM_OPERATIONS_READ"])?;
        q.validate()?;
        self.repo.diagnostics(&q)
    }
    pub fn activity(&self, q: AuditFilter) -> Result<Vec<Activity>> {
        self.access.require(&["PLATFORM_AUDIT_READ"])?;
        q.validate()?;
        self.repo.activity(&q)
    }
    pub fn settings(&self) -> Result<SystemSettings> {
        self.access.require(&["PLATFORM_SETTINGS_READ"])?;
        self.repo.settings()
    }
    pub fn operators(&self) -> Result<Vec<Operator>> {
        self.access.require(&["PLATFORM_USER_READ"])?;
        self.repo.operators()
    }
    pub fn change(&self, input: Change, now: Instant) -> Result<Changed> {
        input.validate()?;
        let permission = match &input {
            Change::Retry(_) => "PLATFORM_OPERATIONS_RETRY",
            Change::Organization(_) => "PLATFORM_ORGANIZATION_MANAGE",
            Change::School(_) => "PLATFORM_SCHOOL_MANAGE",
            Change::Settings(_) => "PLATFORM_SETTINGS_MANAGE",
            Change::Operator(_) => "PLATFORM_USER_MANAGE",
        };
        self.access.require(&[permission])?;
        if let Some(saved) = self.repo.previous_change(self.me(), &input)? {
            return Ok(saved);
        }
        let result = match &input {
            Change::Retry(cmd) => {
                if self
                    .repo
                    .tenant(&cmd.school_id)?
                    .is_some_and(|s| !s.policy.active)
                {
                    return Err(Error::Conflict("SCHOOL_SUSPENDED","School access is suspended. Account and owner support access remain available.".into()));
                }
                self.repo
                    .job(&cmd.id)?
                    .ok_or_else(Retry::unavailable)?
                    .check_retry(cmd)?;
                Changed::Retried(cmd.id.clone())
            }
            Change::Organization(update) => {
                let previous = self.repo.organization(&update.id)?;
                let occupied = update.organization.archived && self.repo.has_schools(&update.id)?;
                Changed::Organization(update.save(previous.as_ref(), occupied, now)?)
            }
            Change::School(update) => {
                if self.repo.outstanding(Some(&update.school_id))?.is_some() {
                    return Err(Error::Conflict(
                        "ADMIN_REVISION_CONFLICT",
                        "School ownership is changing".into(),
                    ));
                }
                let school = self.repo.tenant(&update.school_id)?.ok_or_else(|| {
                    Error::Conflict("SCHOOL_NOT_FOUND", "School not found".into())
                })?;
                let org = match &update.organization_id {
                    Some(id) => self.repo.organization(id)?,
                    None => None,
                };
                let next = school.revise(update, org.as_ref())?;
                let effective = next.effective(&self.repo.settings()?);
                Changed::School(Box::new(next), effective)
            }
            Change::Settings(update) => Changed::Settings(self.repo.settings()?.update(update)?),
            Change::Operator(update) => {
                let users = self.repo.operators()?;
                let target = users.iter().find(|u| u.id == update.id).ok_or_else(|| {
                    Error::Conflict("PLATFORM_USER_NOT_FOUND", "Operator not found".into())
                })?;
                self.access.delegate(&target.id, &update.permissions)?;
                let next = target.update(update, now)?;
                if !users
                    .iter()
                    .filter(|u| u.id != target.id)
                    .chain(std::iter::once(&next))
                    .any(|u| {
                        u.is_active && u.permissions.iter().any(|p| p == "PLATFORM_USER_MANAGE")
                    })
                {
                    return Err(Error::Conflict(
                        "PLATFORM_LAST_MANAGER",
                        "Keep at least one active operator manager".into(),
                    ));
                }
                Changed::Operator(next)
            }
        };
        self.repo.commit_change(self.me(), &input, &result, now)?;
        Ok(result)
    }
}
impl<R: Administration> Platform<'_, R> {
    pub fn deactivate(
        &self,
        id: ActorId,
        request_id: String,
        revision: u32,
        reason: String,
        now: Instant,
    ) -> Result<Changed> {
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
}
/// Only the school adapter may consume this projection, after verifying the school
/// name on the selected object. The platform has no access to school records.
pub fn capabilities(repo: &impl Administration, id: &SchoolId) -> Result<Effective> {
    let settings = repo.settings()?;
    match repo.tenant(id)? {
        Some(tenant) => Ok(tenant.effective(&settings)),
        None => Ok(SchoolPolicy {
            active: true,
            automatic_invitations: None,
            teacher_codes: None,
            spark: None,
            organization_id: None,
            notifications: None,
            reason: String::new(),
        }
        .effective(id.clone(), 0, &settings)),
    }
}
pub fn preferences(
    repo: &impl Administration,
    p: &Principal,
    m: support::Manager,
    cmd: Option<PreferenceChange>,
    at: Instant,
) -> Result<PreferenceView> {
    if p.teacher_scope.is_some() || p.subject != m.subject {
        return Err(Error::Forbidden);
    }
    let mut tenant = repo.tenant(&m.school_id)?.ok_or(Error::Forbidden)?;
    if !tenant.policy.active {
        return Err(Error::Suspended);
    }
    let owner = tenant.owner_subject_id.as_ref() == Some(&p.subject);
    if !owner
        && (!m.configure
            || cmd
                .as_ref()
                .is_some_and(|c| c.preferences.notifications.is_some()))
    {
        return Err(Error::Forbidden);
    }
    let settings = repo.settings()?;
    let Some(mut change) = cmd else {
        return Ok(tenant.preferences(&settings));
    };
    change.request_id = change.request_id.trim().into();
    if change.request_id.is_empty() || change.request_id.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid request identifier"));
    }
    if let Some(previous) = repo.preference_replay(&m, &change)? {
        return Ok(previous);
    }
    tenant.change_preferences(&change, &settings)?;
    let result = tenant.preferences(&settings);
    repo.save_preferences(&m, &change, &tenant, &result, at)?;
    Ok(result)
}
