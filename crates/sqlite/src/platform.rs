use super::{Sql, Store, encode};
use chrono::{NaiveDate, SecondsFormat};
use edaya_application::platform::Administration;
use edaya_domain::{platform::*, *};
use serde::Deserialize;

pub const SCHEMA: &str = concat!(
    include_str!("languages.sql"),
    "\n",
    include_str!("platform.sql"),
    "\n",
    include_str!("delivery.sql")
);
pub struct PlatformStore<D>(pub(super) Store<D>);
impl<D: Sql> PlatformStore<D> {
    pub fn messaging(&self) -> &impl edaya_application::messaging::Messaging {
        &self.0
    }
    pub fn new(db: D) -> Self {
        Self(Store(db))
    }
    fn count(&self, sql: &str, args: &[&str]) -> Result<u64> {
        self.0.query(sql, args)?.pop().ok_or(Error::Storage)
    }
}

/// Run inside the Platform transaction. Only a private binding may supply
/// the first operator. Existing grants, revocations and settings always win.
pub fn bootstrap(db: &impl Sql, configured: Option<&str>, now: Instant) -> Result<()> {
    if db
        .documents("SELECT '1' AS doc FROM system_settings WHERE slot=1", &[])?
        .is_empty()
    {
        db.execute(
            "INSERT INTO system_settings(slot,doc) VALUES(1,?)",
            &[&encode(&SystemSettings::initial(now))?],
        )?;
    }
    if let Some(raw) = configured
        && db
            .documents("SELECT '1' AS doc FROM operators LIMIT 1", &[])?
            .is_empty()
    {
        bootstrap_verified(db, raw, now)?;
    }
    Ok(())
}
pub fn bootstrap_verified(db: &impl Sql, raw: &str, now: Instant) -> Result<()> {
    let first: FirstOperator = serde_json::from_str(raw).map_err(|_| Error::Storage)?;
    let operator = first.activate(ActorId::new(&uuid::Uuid::new_v4().to_string())?, now)?;
    if !db.documents("SELECT '1' AS doc FROM operators WHERE subject=? OR lower(json_extract(doc,'$.email'))=? LIMIT 1",&[operator.subject_id.as_str(),&operator.email])?.is_empty(){return Ok(())}
    db.execute(
        "INSERT INTO operators(doc) VALUES(?)",
        &[&encode(&operator)?],
    )?;
    db.execute(
        "INSERT INTO platform_audit(id,actor,action,resource_type,resource_id,outcome,created_at)
            VALUES(?,'bootstrap','platform.operator.create','operator',?,'succeeded',?)",
        &[
            &uuid::Uuid::new_v4().to_string(),
            operator.subject_id.as_str(),
            &iso(now),
        ],
    )?;
    Ok(())
}

#[derive(Deserialize)]
struct InitialPlatformJob {
    #[serde(flatten)]
    job: Job,
    version: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitialPlatform {
    #[serde(default)]
    deliveries: Vec<edaya_domain::delivery::Delivery>,
    #[serde(default)]
    jobs: Vec<InitialPlatformJob>,
    settings: SystemSettings,
    operators: Vec<Operator>,
    schools: Vec<Tenant>,
    organizations: Vec<Organization>,
    #[serde(default)]
    memberships: Vec<(SubjectId, SchoolId)>,
}
impl InitialPlatform {
    pub fn initialize(&self, db: &impl Sql) -> Result<()> {
        db.execute(
            "INSERT INTO system_settings(slot,doc) VALUES(1,?)",
            &[&encode(&self.settings)?],
        )?;
        for (subject, school) in &self.memberships {
            db.execute(
                "INSERT OR IGNORE INTO membership_index(subject,school) VALUES(?,?)",
                &[subject.as_str(), school.as_str()],
            )?;
        }
        for row in &self.deliveries {
            super::delivery::seed(db, row)?;
            let s = &row.message.summary;
            let channel = row.outcomes();
            let has = |status| {
                if channel.iter().any(|c| c.confirmation == status) {
                    "1"
                } else {
                    "0"
                }
            };
            db.execute("INSERT INTO delivery_summary(id,created_at,failed,uncertain,summary_only) VALUES(?,?,?,?,?)",
                &[&s.id,&iso(s.created_at),has(delivery::Confirmation::Failed),has(delivery::Confirmation::Uncertain),if row.trail.is_none(){"1"}else{"0"}])?;
        }
        for value in &self.jobs {
            let job = &value.job;
            db.execute("INSERT INTO platform_jobs(id,school,status,version,kind,failure_code,attempts,updated_at) VALUES(?,nullif(?,''),?,CAST(? AS INTEGER),?,nullif(?,''),CAST(? AS INTEGER),?)",
                &[&job.id,job.school_id.as_ref().map_or("",SchoolId::as_str),&job.status,&value.version.to_string(),&job.kind,job.failure_code.as_deref().unwrap_or(""),&job.attempts.to_string(),&iso(job.updated_at)])?;
        }
        for user in &self.operators {
            db.execute("INSERT INTO operators(doc) VALUES(?)", &[&encode(user)?])?;
        }
        for org in &self.organizations {
            let search = format!(
                "{} {} {}",
                org.id,
                org.name,
                org.email.as_deref().unwrap_or_default()
            )
            .to_lowercase();
            db.execute(
                "INSERT INTO organizations(doc,search) VALUES(?,?)",
                &[&encode(org)?, &search],
            )?;
        }
        for tenant in &self.schools {
            let search =
                format!("{} {} {}", tenant.name, tenant.short_name, tenant.id).to_lowercase();
            db.execute(
                "INSERT INTO tenants(doc,name_key,search) VALUES(?,?,?)",
                &[&encode(tenant)?, &tenant.name.to_lowercase(), &search],
            )?;
        }
        Ok(())
    }
}
fn iso(at: Instant) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl<D: Sql> edaya_application::delivery::InspectionStore for PlatformStore<D> {
    fn delivery(&self, id: &str) -> Result<Option<delivery::Delivery>> {
        self.0.delivery(id)
    }
    fn scan(
        &self,
        q: &delivery::Filter,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<delivery::Delivery>> {
        self.0.scan(q, offset, limit)
    }
}
impl<D: Sql> Administration for PlatformStore<D> {
    fn audit_delivery(
        &self,
        user: &Operator,
        at: Instant,
        read: edaya_application::delivery::Audit<'_>,
        count: usize,
    ) -> Result<()> {
        use edaya_application::delivery::Audit;
        let (op, school, id, filters) = match read {
            Audit::Page(q) => (
                "list",
                q.school_id.as_ref().map_or("", SchoolId::as_str),
                "",
                encode(q)?,
            ),
            Audit::Detail(s) => (
                "inspect",
                s.school_id.as_str(),
                s.id.as_str(),
                "{}".to_string(),
            ),
        };
        self.0.0.execute("INSERT INTO delivery_reads(id,actor,subject,operation,school,delivery,filters,read_at,result_count)
            VALUES (?,?,?,?,nullif(?,''),nullif(?,''),?,?,?)",
            &[&uuid::Uuid::new_v4().to_string(),user.id.as_str(),user.subject_id.as_str(),op,school,id,&filters,&iso(at),&count.to_string()])
    }
    fn tenant(&self, id: &SchoolId) -> Result<Option<Tenant>> {
        Ok(self
            .0
            .query("SELECT doc FROM tenants WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn organization(&self, id: &str) -> Result<Option<Organization>> {
        Ok(self
            .0
            .query("SELECT doc FROM organizations WHERE id=?", &[id])?
            .pop())
    }
    fn has_schools(&self, id: &str) -> Result<bool> {
        Ok(!self
            .0
            .0
            .documents(
                "SELECT '1' AS doc FROM tenants WHERE organization=? LIMIT 1",
                &[id],
            )?
            .is_empty())
    }
    fn operators(&self) -> Result<Vec<Operator>> {
        self.0
            .query("SELECT doc FROM operators ORDER BY rowid", &[])
    }
    fn preference_replay(
        &self,
        m: &support::Manager,
        c: &PreferenceChange,
    ) -> Result<Option<PreferenceView>> {
        let record:Option<(String,PreferenceView)>=self.0.query("SELECT json_array(digest,json(result)) AS doc FROM administration_changes WHERE subject=? AND command='school.preferences.update' AND request_id=?",&[m.subject.as_str(),&c.request_id])?.pop();
        let Some((digest, v)) = record else {
            return Ok(None);
        };
        if digest != change_digest(&(&m.school_id, c))? {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "Request identity was already used with different input".into(),
            ));
        }
        Ok(Some(v))
    }
    fn save_preferences(
        &self,
        m: &support::Manager,
        c: &PreferenceChange,
        t: &Tenant,
        v: &PreferenceView,
        at: Instant,
    ) -> Result<()> {
        let now = iso(at);
        let school = t.id.as_str();
        let subject = m.subject.as_str();
        self.0.0.execute(
            "UPDATE tenants SET doc=? WHERE id=?",
            &[&encode(t)?, school],
        )?;
        self.0.0.execute("INSERT INTO platform_audit(id,actor,school,action,resource_type,resource_id,outcome,created_at) VALUES(?,?,?,'school.preferences.update','school',?,'succeeded',?)",&[&uuid::Uuid::new_v4().to_string(),subject,school,school,&now])?;
        self.0.0.execute("INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at) VALUES(?,?,'school.preferences.update',?,?,?,?,'',?)",&[subject,m.staff_id.as_str(),&c.request_id,&change_digest(&(&m.school_id,c))?,&encode(v)?,school,&now])
    }
    fn previous_change(&self, caller: &Operator, input: &Change) -> Result<Option<Changed>> {
        let Some((digest,output))=self.0.query::<(String,Changed)>(
          "SELECT json_array(digest,json(result)) AS doc FROM administration_changes WHERE subject=? AND command=? AND request_id=?",
          &[caller.subject_id.as_str(),input.command(),input.request_id()])?.pop() else{return Ok(None)};
        if digest != change_digest(input)? {
            return Err(Error::Conflict(
                "COMMAND_REPLAY_CONFLICT",
                "The request ID is already associated with another command payload".into(),
            ));
        }
        Ok(Some(output))
    }
    fn commit_change(
        &self,
        caller: &Operator,
        input: &Change,
        output: &Changed,
        now: Instant,
    ) -> Result<()> {
        let target = match output {
            Changed::Retried(id) => {
                // The eligibility view is also used for the count and list.
                let Change::Retry(cmd) = input else {
                    return Err(Error::Storage);
                };
                let ids=self.0.0.documents("UPDATE platform_jobs SET status='pending',attempts=0,next_attempt_at=?1,updated_at=?1,lease_id=NULL,lease_expires_at=NULL,failure_code=NULL
                    WHERE id=?2 AND school=?3 AND updated_at=?4 AND id IN (SELECT id FROM diagnostic_jobs WHERE retryable=1) RETURNING id AS doc",
                    &[&iso(now),id,cmd.school_id.as_str(),&iso(cmd.updated_at)])?;
                if ids.len() != 1 {
                    return Err(Retry::unavailable());
                }
                self.0.0.execute("INSERT OR IGNORE INTO school_retries(id,school) SELECT id,? FROM retryable_sources WHERE id=?",&[cmd.school_id.as_str(),id])?;
                id.as_str()
            }
            Changed::School(school, _) => {
                self.0.0.execute(
                    "UPDATE tenants SET doc=? WHERE id=?",
                    &[&encode(school)?, school.id.as_str()],
                )?;
                if !school.policy.active {
                    self.0.0.execute("UPDATE support_grants SET revoked_at=?,doc=json_set(doc,'$.status','revoked','$.revision',(doc->>'$.revision')+1) WHERE school_id=? AND revoked_at IS NULL",&[&iso(now),school.id.as_str()])?;
                }
                school.id.as_str()
            }
            Changed::Organization(org) => {
                let search = format!(
                    "{} {} {}",
                    org.id,
                    org.name,
                    org.email.as_deref().unwrap_or_default()
                )
                .to_lowercase();
                self.0.0.execute("INSERT INTO organizations(doc,search) VALUES(?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,search=excluded.search",&[&encode(org)?,&search])?;
                org.id.as_str()
            }
            Changed::Settings(row) => {
                self.0.0.execute(
                    "UPDATE system_settings SET doc=? WHERE slot=1",
                    &[&encode(row)?],
                )?;
                "system"
            }
            Changed::Operator(row) => {
                self.0.0.execute(
                    "UPDATE operators SET doc=? WHERE id=?",
                    &[&encode(row)?, row.id.as_str()],
                )?;
                if !row.is_active
                    || !row
                        .permissions
                        .iter()
                        .any(|p| p == "PLATFORM_SUPPORT_ACCESS")
                {
                    self.0.0.execute("UPDATE support_grants SET revoked_at=?,doc=json_set(doc,'$.status','revoked','$.revision',(doc->>'$.revision')+1) WHERE operator_id=? AND revoked_at IS NULL",&[&now.to_rfc3339(),row.id.as_str()])?;
                }
                row.id.as_str()
            }
        };
        self.0.0.execute(
            "INSERT INTO platform_audit(id,actor,school,action,resource_type,resource_id,reason,outcome,created_at)
             VALUES(?,?,nullif(?,''),?,?,?,nullif(?,''),'succeeded',?)",
             &[&uuid::Uuid::new_v4().to_string(),caller.subject_id.as_str(),match input{
                Change::School(c)=>c.school_id.as_str(),Change::Retry(c)=>c.school_id.as_str(),_=>""
             },input.command(),match input{
                Change::School(_)=>"school",Change::Settings(_)=>"settings",Change::Organization(_)=>"organization",Change::Operator(_)=>"operator",Change::Retry(_)=>"job"
             },target,input.reason(),&iso(now)])?;
        self.0.0.execute(
            "INSERT INTO administration_changes(subject,actor,command,request_id,digest,result,resource,reason,recorded_at) VALUES(?,?,?,?,?,?,?,?,?)",
            &[caller.subject_id.as_str(),caller.id.as_str(),input.command(),input.request_id(),&change_digest(input)?,&encode(output)?,target,input.reason(),&now.to_rfc3339_opts(SecondsFormat::Millis,true)])
    }
    fn operator(&self, subject: &SubjectId) -> Result<Option<Operator>> {
        Ok(self
            .0
            .query(
                "SELECT doc FROM operators WHERE subject=?",
                &[subject.as_str()],
            )?
            .pop())
    }
    fn settings(&self) -> Result<SystemSettings> {
        self.0
            .query("SELECT doc FROM system_settings WHERE slot=1", &[])?
            .pop()
            .ok_or(Error::Conflict(
                "ADMIN_SETTINGS_UNAVAILABLE",
                "Platform settings have not been initialized".into(),
            ))
    }
    fn directory(&self, q: &DirectoryQuery) -> Result<(Vec<Tenant>, u64)> {
        let mut filter = String::from(" FROM tenants WHERE 1");
        let mut args: Vec<&str> = vec![];
        if let Some(id) = &q.id {
            filter.push_str(" AND id=?");
            args.push(id.as_str());
        }
        if let Some(active) = q.active {
            filter.push_str(if active {
                " AND active=1"
            } else {
                " AND active=0"
            });
        }
        match &q.organization {
            OrganizationFilter::Any => {}
            OrganizationFilter::Unassigned => filter.push_str(" AND organization IS NULL"),
            OrganizationFilter::Assigned(id) => {
                filter.push_str(" AND organization=?");
                args.push(id);
            }
        }
        let search = q.search.as_deref().unwrap_or_default().to_lowercase();
        if !search.is_empty() {
            filter.push_str(" AND instr(search,?)>0");
            args.push(&search);
        }
        let total = self.count(
            &format!("SELECT CAST(count(*) AS TEXT) AS doc{filter}"),
            &args,
        )?;
        let limit = q.limit.to_string();
        let offset = q.offset.to_string();
        args.push(&limit);
        args.push(&offset);
        let rows = self.0.query(
            &format!("SELECT doc{filter} ORDER BY name_key,id LIMIT ? OFFSET ?"),
            &args,
        )?;
        Ok((rows, total))
    }
    fn organizations(&self, q: &OrganizationQuery) -> Result<Vec<Organization>> {
        let ids = encode(&q.ids)?;
        self.0.query("SELECT doc FROM organizations WHERE (?1='null' OR id IN (SELECT value FROM json_each(?1)))
            AND instr(search,?2)>0 ORDER BY json_extract(doc,'$.createdAt') DESC, id LIMIT ?3 OFFSET ?4",
            &[&ids,&q.search.as_deref().unwrap_or_default().to_lowercase(),&q.limit.to_string(),&q.offset.to_string()])
    }
    fn usage(&self, today: NaiveDate) -> Result<Usage> {
        self.0.query("SELECT json_object('coverageStart',min(day),
            'humanActive7',count(DISTINCT school) FILTER(WHERE kind='human' AND day>=date(?1,'-6 days')),
            'humanActive30',count(DISTINCT school) FILTER(WHERE kind='human' AND day>=date(?1,'-29 days')),
            'machineRequests30',coalesce(sum(requests) FILTER(WHERE kind='machine' AND day>=date(?1,'-29 days')),0),
            'schools',(SELECT count(*) FROM tenants)) AS doc FROM daily_usage",&[&today.to_string()])?.pop().ok_or(Error::Storage)
    }
    fn conversions(&self, from: Instant, to: Instant) -> Result<Conversions> {
        self.0.query("SELECT json_object('issued',count(*),'converted',count(*) FILTER(WHERE i.status='consumed'),
            'onboardingCompleted',count(*) FILTER(WHERE i.status='consumed' AND json_extract(t.doc,'$.onboardingCompleted')=1)) AS doc
            FROM invitation_cohort i LEFT JOIN tenants t ON i.school=t.id WHERE i.created_at BETWEEN ? AND ?",&[&iso(from),&iso(to)])?.pop().ok_or(Error::Storage)
    }
    fn suspended(&self) -> Result<u64> {
        self.count(
            "SELECT CAST(count(*) AS TEXT) AS doc FROM tenants WHERE active=0",
            &[],
        )
    }
    fn jobs(&self) -> Result<u64> {
        self.count(
            "SELECT CAST(count(*) AS TEXT) AS doc FROM diagnostic_jobs WHERE retryable=1",
            &[],
        )
    }
    fn job(&self, id: &str) -> Result<Option<Job>> {
        Ok(self
            .0
            .query("SELECT doc FROM job_projections WHERE id=?", &[id])?
            .pop())
    }
    fn diagnostics(&self, q: &JobsFilter) -> Result<Vec<Job>> {
        self.0.query(
            "SELECT doc FROM job_projections WHERE
            (?1->>'$.schoolId' IS NULL OR school=?1->>'$.schoolId') AND
            (?1->>'$.kind' IS NULL OR kind=?1->>'$.kind') AND
            (?1->>'$.status' IS NULL OR status=?1->>'$.status') AND
            (?1->>'$.failureCode' IS NULL OR failure_code=?1->>'$.failureCode') AND
            (?1->>'$.retryable' IS NULL OR retryable=?1->>'$.retryable') AND
            (?1->>'$.from' IS NULL OR julianday(updated_at)>=julianday(?1->>'$.from')) AND
            (?1->>'$.to' IS NULL OR julianday(updated_at)<=julianday(?1->>'$.to'))
            ORDER BY updated_at DESC,id LIMIT coalesce(?1->>'$.limit',25) OFFSET ?1->>'$.offset'",
            &[&encode(q)?],
        )
    }
    fn activity(&self, q: &AuditFilter) -> Result<Vec<Activity>> {
        self.0.query("SELECT json_object('id',id,'actorId',actor,'schoolId',school,'action',action,'resourceType',resource_type,
             'resourceId',resource_id,'reason',reason,'outcome',outcome,'createdAt',created_at) AS doc FROM platform_audit
             WHERE (?1->>'$.schoolId' IS NULL OR school=?1->>'$.schoolId') AND
             (?1->>'$.actorId' IS NULL OR actor=?1->>'$.actorId') AND
             (?1->>'$.action' IS NULL OR action=?1->>'$.action') AND
             (?1->>'$.outcome' IS NULL OR outcome=?1->>'$.outcome') AND
             (?1->>'$.from' IS NULL OR julianday(created_at)>=julianday(?1->>'$.from')) AND
             (?1->>'$.to' IS NULL OR julianday(created_at)<=julianday(?1->>'$.to'))
             ORDER BY created_at DESC,id LIMIT coalesce(?1->>'$.limit',25) OFFSET ?1->>'$.offset'",&[&encode(q)?])
    }
    fn log_attempt(
        &self,
        subject: &SubjectId,
        action: &str,
        denied: bool,
        now: Instant,
    ) -> Result<()> {
        self.0.0.execute("INSERT INTO platform_audit(id,actor,action,resource_type,resource_id,outcome,created_at)
            VALUES(?1,?2,?3,'administration-route',?3,?4,?5)",&[&uuid::Uuid::new_v4().to_string(),subject.as_str(),action,if denied{"denied"}else{"failed"},&iso(now)])
    }
    fn support(&self) -> Result<u64> {
        self.count("SELECT CAST(count(*) AS TEXT) AS doc FROM support_cases WHERE status IN ('open','in-progress','waiting-for-school')",&[])
    }
    fn deliveries(&self, from: Instant, to: Instant) -> Result<Vec<(NaiveDate, DeliveryCount)>> {
        self.0.query("SELECT json_array(date(created_at),json_object('total',count(*),'failed',sum(failed),'uncertain',sum(uncertain),
        'summaryOnly',sum(summary_only))) AS doc FROM delivery_summary WHERE created_at BETWEEN ? AND ? GROUP BY date(created_at)",&[&iso(from),&iso(to)])
    }
    fn audit_inspection(
        &self,
        user: &Operator,
        from: Instant,
        to: Instant,
        count: u64,
    ) -> Result<()> {
        self.0.0.execute("INSERT INTO inspection_reads(id,actor,subject,operation,aggregate_kind,from_time,to_time,result_count)
            VALUES (?,?,?,'list','daily',?,?,?)",&[&uuid::Uuid::new_v4().to_string(),user.id.as_str(),user.subject_id.as_str(),&iso(from),&iso(to),&count.to_string()])
    }
}
impl<D: Sql> edaya_application::Directory for PlatformStore<D> {
    fn candidates(&self, subject: &SubjectId) -> Result<Vec<SchoolId>> {
        self.0.query(
            "SELECT json_quote(school) AS doc FROM membership_index WHERE subject=? ORDER BY rowid",
            &[subject.as_str()],
        )
    }
}
fn change_digest(change: &impl serde::Serialize) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(format!("{:x}", Sha256::digest(encode(change)?.as_bytes())))
}
