use super::store::iso;
use crate::{Sql, common::encode};
use edaya_kernel::delivery;
use edaya_platform::domain::*;
use serde::Deserialize;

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
    deliveries: Vec<edaya_kernel::delivery::Delivery>,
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
            crate::common::delivery::seed(db, row)?;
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
