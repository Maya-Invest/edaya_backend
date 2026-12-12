use super::{
    Profiles,
    platform::{Administration, Platform},
    shell,
};
use edaya_authorization::Actor;
use edaya_domain::{
    ActorId, Error, Instant, Principal, Result, SchoolId, SubjectId,
    platform::{Operator, Tenant},
    support::*,
};

pub trait Cases {
    fn ticket(&self, id: &str) -> Result<Option<Case>>;
    fn tickets(&self, school: Option<&SchoolId>, q: &Filter) -> Result<Vec<Case>>;
    fn grants(&self, school: Option<&SchoolId>, q: &Filter) -> Result<Vec<AccessGrant>>;
    fn grant(&self, id: &str) -> Result<Option<AccessGrant>>;
    fn support_id(&self) -> String;
    fn support_replay(&self, subject: &SubjectId, input: &Command) -> Result<Option<Change>>;
    fn save_support(
        &self,
        subject: &SubjectId,
        actor: &ActorId,
        cmd: &Command,
        result: &Change,
        now: Instant,
    ) -> Result<()>;
}

pub fn manager(store: &impl Profiles, actor: &Actor) -> Result<Manager> {
    let p = actor.profile();
    let member = shell::member(store, actor, &p.actor_id)?;
    if member.account_kind != "human" || !member.is_active {
        return Err(Error::Forbidden);
    }
    Ok(Manager {
        school_id: p.school_id.clone(),
        staff_id: p.actor_id.clone(),
        subject: p.subject_id.clone(),
        configure: actor.school_grant("ACCESS_CONTROL_MANAGE"),
    })
}
pub fn view(store: &impl Profiles, permit: Permit) -> Result<View> {
    if store.school_info()?.id != permit.school {
        return Err(Error::Forbidden);
    }
    Ok(match permit.action {
        Action::Summary => View::Summary,
        Action::Structure => View::Structure(Structure {
            academic_years: store.school_years()?.len() as u64,
            grade_levels: store.grades()?.len() as u64,
            class_groups: store.classes()?.len() as u64,
        }),
        Action::Onboarding => {
            let owner = store.members()?.into_iter().find(|m| {
                m.school_id == permit.school && m.subject_id.as_ref() == Some(&permit.owner)
            });
            View::Onboarding(Onboarding {
                completed: owner
                    .as_ref()
                    .is_some_and(|m| m.onboarding_wizard_completed_at.is_some()),
                step: owner
                    .and_then(|m| m.onboarding_max_reached_step)
                    .unwrap_or(1),
            })
        }
    })
}
enum Role<'a, R> {
    Admin(Platform<'a, R>),
    School(Manager, Context),
}
pub struct Support<'a, R> {
    repo: &'a R,
    role: Role<'a, R>,
    now: Instant,
}
fn active(row: &Tenant) -> Result<()> {
    if !row.policy.active {
        return Err(Error::Conflict(
            "SCHOOL_SUSPENDED",
            "School access is suspended. Account and owner support access remain available.".into(),
        ));
    }
    Ok(())
}
impl<'a, R: Administration> Support<'a, R> {
    pub fn open(repo: &'a R, p: &Principal, staff: Option<Manager>, now: Instant) -> Result<Self> {
        let role = if let Some(m) = staff {
            if m.subject != p.subject || p.teacher_scope.is_some() {
                return Err(Error::Forbidden);
            }
            let school = repo.tenant(&m.school_id)?.ok_or(Error::Forbidden)?;
            let is_owner = school.owner_subject_id.as_ref() == Some(&p.subject);
            if !is_owner {
                active(&school)?;
                if !m.configure {
                    return Err(Error::Forbidden);
                }
            }
            Role::School(
                m,
                Context {
                    school_id: school.id,
                    is_owner,
                    active: school.policy.active,
                },
            )
        } else {
            Role::Admin(Platform::open(repo, p)?)
        };
        Ok(Self { repo, role, now })
    }
    pub fn context(&self) -> Result<&Context> {
        if let Role::School(_, c) = &self.role {
            Ok(c)
        } else {
            Err(Error::Forbidden)
        }
    }
    fn actor(&self) -> (&SubjectId, &ActorId) {
        match &self.role {
            Role::Admin(a) => (&a.me().subject_id, &a.me().id),
            Role::School(m, _) => (&m.subject, &m.staff_id),
        }
    }
    fn admin(&self, permission: &str) -> Result<&Operator> {
        let Role::Admin(a) = &self.role else {
            return Err(Error::Forbidden);
        };
        a.access.require(&[permission])?;
        Ok(a.me())
    }
    fn scope(&self, write: bool) -> Result<Option<&SchoolId>> {
        if let Role::School(m, _) = &self.role {
            return Ok(Some(&m.school_id));
        }
        self.admin(if write {
            "PLATFORM_SUPPORT_MANAGE"
        } else {
            "PLATFORM_SUPPORT_READ"
        })?;
        Ok(None)
    }
    fn scope_case(&self, id: &SchoolId) -> Result<()> {
        if self.scope(true)?.is_some_and(|s| s != id) {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
    fn tenant(&self, id: &SchoolId) -> Result<Tenant> {
        self.repo.tenant(id)?.ok_or(Error::Forbidden)
    }
    fn ticket(&self, id: &str) -> Result<Case> {
        self.repo
            .ticket(id)?
            .ok_or_else(|| Error::Conflict("SUPPORT_CASE_UNAVAILABLE", "Case unavailable".into()))
    }
    fn operator(&self, id: &ActorId, permission: &str) -> Result<bool> {
        Ok(self
            .repo
            .operators()?
            .into_iter()
            .any(|o| o.id == *id && o.is_active && o.permissions.iter().any(|v| v == permission)))
    }
    pub fn list(&self, mut q: Filter) -> Result<Vec<Case>> {
        let school = self.scope(false)?;
        q.validate()?;
        let mut rows = self.repo.tickets(school, &q)?;
        if let Some(school) = school {
            for r in &mut rows {
                if r.school_id != *school {
                    return Err(Error::Forbidden);
                }
                r.public()
            }
        }
        Ok(rows)
    }
    pub fn grants(&self, mut q: Filter) -> Result<Vec<AccessGrant>> {
        q.validate()?;
        self.repo.grants(self.scope(false)?, &q)
    }
    fn decide_access(&self, q: &Decide) -> Result<AccessGrant> {
        let grant = self.repo.grant(&q.id)?.ok_or(Error::Forbidden)?;
        match &self.role {
            Role::Admin(_)
                if q.decision == Decision::Revoke
                    && self.admin("PLATFORM_SUPPORT_ACCESS")?.id == grant.operator_id => {}
            Role::School(m, c)
                if c.is_owner
                    && grant.school_id == m.school_id
                    && grant.owner_subject_id == m.subject => {}
            _ => return Err(Error::Forbidden),
        }
        Ok(grant)
    }
    fn authorize(&self, input: &Command) -> Result<()> {
        match input {
            Command::Create(q) => self.scope_case(&q.school_id)?,
            Command::Update(_) => {
                self.admin("PLATFORM_SUPPORT_MANAGE")?;
            }
            Command::Reply(q) => {
                self.scope_case(&self.ticket(&q.id)?.school_id)?;
                if q.internal && matches!(self.role, Role::School(..)) {
                    return Err(Error::Forbidden);
                }
            }
            Command::Request(_) => {
                self.admin("PLATFORM_SUPPORT_ACCESS")?;
            }
            Command::Decide(q) => {
                self.decide_access(q)?;
            }
            Command::Read(q) => {
                self.permit(q)?;
            }
        }
        Ok(())
    }
    pub fn permit(&self, q: &Read) -> Result<Permit> {
        let caller = self.admin("PLATFORM_SUPPORT_ACCESS")?;
        let grant = self.repo.grant(&q.grant_id)?.ok_or(Error::Forbidden)?;
        if grant.status != GrantState::Approved
            || grant.operator_id != caller.id
            || !grant.actions.contains(&q.action)
            || grant.expires_at <= self.now
        {
            return Err(Error::Forbidden);
        }
        let school = self.tenant(&grant.school_id)?;
        active(&school)?;
        let case = self.ticket(&grant.case_id)?;
        if school.owner_subject_id.as_ref() != Some(&grant.owner_subject_id)
            || case.status.done()
            || case.school_id != school.id
        {
            return Err(Error::Forbidden);
        }
        Ok(Permit {
            school: school.id,
            owner: grant.owner_subject_id,
            action: q.action,
        })
    }
    fn read(&self, q: &Read, view: Option<View>) -> Result<Change> {
        let permit = self.permit(q)?;
        let mut data = Projection {
            school_id: permit.school,
            action: q.action,
            summary: None,
            structure: None,
            onboarding: None,
        };
        match (q.action, view) {
            (Action::Summary, Some(View::Summary)) => {
                let s = self.tenant(&data.school_id)?;
                data.summary = Some(Summary {
                    name: s.name,
                    city: s.city,
                    country: s.country,
                })
            }
            (Action::Structure, Some(View::Structure(s))) => data.structure = Some(s),
            (Action::Onboarding, Some(View::Onboarding(o))) => data.onboarding = Some(o),
            _ => return Err(Error::Storage),
        }
        Ok(Change::Read(q.grant_id.clone(), data))
    }
    fn request(&self, q: &Request) -> Result<Change> {
        let case = self.ticket(&q.case_id)?;
        let school = self.tenant(&case.school_id)?;
        active(&school)?;
        if case.status.done() {
            return Err(Error::Forbidden);
        }
        let mut actions = Vec::new();
        for &a in &q.actions {
            if !actions.contains(&a) {
                actions.push(a)
            }
        }
        Ok(Change::Grant(AccessGrant {
            id: self.repo.support_id(),
            school_id: school.id,
            case_id: case.id,
            actions,
            operator_id: self.actor().1.clone(),
            status: GrantState::Requested,
            owner_subject_id: school.owner_subject_id.ok_or(Error::Forbidden)?,
            expires_at: self.now + chrono::Duration::minutes(q.minutes.into()),
            approved_at: None,
            revision: 1,
            created_at: self.now,
        }))
    }
    fn decide(&self, q: &Decide) -> Result<Change> {
        let mut grant = self.decide_access(q)?;
        if q.decision == Decision::Approve {
            active(&self.tenant(&grant.school_id)?)?;
            if grant.status != GrantState::Requested
                || grant.expires_at <= self.now
                || !self.operator(&grant.operator_id, "PLATFORM_SUPPORT_ACCESS")?
                || self.ticket(&grant.case_id)?.status.done()
            {
                return Err(Error::Forbidden);
            }
            grant.status = GrantState::Approved;
            grant.approved_at = Some(self.now)
        } else {
            grant.status = GrantState::Revoked
        }
        check_revision(grant.revision, q.revision)?;
        grant.revision += 1;
        Ok(Change::Grant(grant))
    }
    pub fn execute(&self, mut input: Command, view: Option<View>) -> Result<Change> {
        input.validate()?;
        self.authorize(&input)?;
        let (subject, actor) = self.actor();
        let mut result = if let Some(prior) = self.repo.support_replay(subject, &input)? {
            prior
        } else {
            let now = self.now;
            let value = match &input {
                Command::Create(q) => {
                    self.tenant(&q.school_id)?;
                    Change::Case(Case {
                        id: self.repo.support_id(),
                        school_id: q.school_id.clone(),
                        subject: q.subject.clone(),
                        description: q.description.clone(),
                        assignee_id: None,
                        priority: Priority::Normal,
                        status: edaya_domain::support::Status::Open,
                        created_by: subject.clone(),
                        replies: vec![],
                        revision: 1,
                        created_at: now,
                        updated_at: now,
                    })
                }
                Command::Update(q) => {
                    let mut row = self.ticket(&q.id)?;
                    if let Some(id) = &q.assignee_id
                        && !self.operator(id, "PLATFORM_SUPPORT_READ")?
                    {
                        return Err(Error::Conflict(
                            "SUPPORT_ASSIGNEE_UNAVAILABLE",
                            "Choose an active support operator".into(),
                        ));
                    }
                    row.edit(q.revision, now)?;
                    row.assignee_id = q.assignee_id.clone();
                    row.status = q.status;
                    row.priority = q.priority;
                    Change::Case(row)
                }
                Command::Reply(q) => {
                    let mut row = self.ticket(&q.id)?;
                    row.edit(q.revision, now)?;
                    row.replies.push(Comment {
                        id: self.repo.support_id(),
                        author_id: subject.clone(),
                        text: q.text.clone(),
                        internal: q.internal,
                        created_at: now,
                    });
                    Change::Case(row)
                }
                Command::Request(q) => self.request(q)?,
                Command::Decide(q) => self.decide(q)?,
                Command::Read(q) => self.read(q, view)?,
            };
            self.repo
                .save_support(subject, actor, &input, &value, now)?;
            value
        };
        if let Role::School(m, _) = &self.role {
            if result.target().1 != &m.school_id {
                return Err(Error::Forbidden);
            }
            if let Change::Case(ticket) = &mut result {
                ticket.public()
            }
        }
        Ok(result)
    }
}
