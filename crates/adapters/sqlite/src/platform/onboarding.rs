use super::PlatformStore;
use crate::{Sql, common::encode};
use edaya_platform::{
    domain::{Tenant, integrations::Client, onboarding::Admission, *},
    ports::onboarding::Admissions,
};
use uuid::Uuid;

impl<D: Sql> Admissions for PlatformStore<D> {
    fn reservation(
        &self,
        invitation: Option<&str>,
        school: Option<&SchoolId>,
    ) -> Result<Option<Admission>> {
        Ok(self
            .0
            .query(
                "SELECT doc FROM school_reservations WHERE invitation=? OR school=? LIMIT 1",
                &[
                    invitation.unwrap_or(""),
                    school.map_or("", SchoolId::as_str),
                ],
            )?
            .pop())
    }
    fn reserve_creation(&self, plan: &Admission) -> Result<()> {
        self.0.0.execute(
            "INSERT INTO school_reservations(school,invitation,doc) VALUES(?,?,?)",
            &[
                plan.school.as_str(),
                plan.invitation.as_deref().ok_or(Error::Forbidden)?,
                &encode(plan)?,
            ],
        )
    }
    fn release_creation(&self, plan: &Admission) -> Result<()> {
        self.0.0.execute(
            "DELETE FROM school_reservations WHERE school=? AND doc->>'$.id'=?",
            &[plan.school.as_str(), &plan.id],
        )
    }
    fn project_completed(&self, school: &SchoolId, subject: &SubjectId) -> Result<()> {
        let args = &[school.as_str(), subject.as_str()];
        self.0.0.execute("UPDATE tenants SET doc=json_set(doc,'$.onboardingCompleted',json('true'),'$.onboardingStep',4) WHERE id=? AND doc->>'$.ownerSubjectId'=?",args)?;
        self.0.0.execute("UPDATE administrative_invitations SET doc=json_set(doc,'$.onboardingCompleted',json('true')) WHERE school=? AND doc->>'$.consumedBy'=?",args)
    }
    fn publish_school(
        &self,
        plan: &Admission,
        tenant: &Tenant,
        spark: &Client,
        hash: &str,
    ) -> Result<()> {
        let db = &self.0.0;
        let school = plan.school.as_str();
        let subject = plan.subject.as_str();
        let id = plan.invitation.as_deref().ok_or(Error::Forbidden)?;
        let search = format!("{} {} {}", tenant.name, tenant.short_name, school).to_lowercase();
        db.execute(
            "INSERT INTO tenants(doc,name_key,search) VALUES(?,?,?)",
            &[&encode(tenant)?, &tenant.name.to_lowercase(), &search],
        )?;
        db.execute(
            "INSERT INTO membership_index(subject,school) VALUES(?,?)",
            &[subject, school],
        )?;
        db.execute(
            "INSERT INTO integrations(doc,key_hash) VALUES(?,?)",
            &[&encode(spark)?, hash],
        )?;
        db.execute("UPDATE administrative_invitations SET school=?1,envelope=NULL,doc=json_set(doc,'$.status','consumed','$.schoolId',?1,'$.consumedBy',?2,'$.revision',(doc->>'$.revision')+1,'$.onboardingCompleted',json(?3)) WHERE id=?4 AND doc->>'$.status'='pending' AND doc->>'$.admittedSubjectId'=?2",
            &[school,subject,if tenant.onboarding_completed{"true"}else{"false"},id])?;
        if db.documents("SELECT id AS doc FROM administrative_invitations WHERE id=? AND school=? AND doc->>'$.consumedBy'=?",&[id,school,subject])?.is_empty(){return Err(Error::Forbidden)}
        db.execute("UPDATE administrative_mail SET status='completed' WHERE status='pending' AND invitation_id=?",&[id])?;
        db.execute(
            "UPDATE invitation_cohort SET status='consumed',school=? WHERE id=?",
            &[school, id],
        )?;
        db.execute("INSERT INTO platform_audit(id,actor,school,action,resource_type,resource_id,outcome,created_at)
            VALUES(?1,?2,?3,?4,'school',?3,'succeeded',?5)",&[&Uuid::new_v4().to_string(),subject,school,if tenant.onboarding_completed{"onboarding.school_provisioned"}else{"onboarding.school_registered"},&tenant.created_at.to_rfc3339_opts(chrono::SecondsFormat::Millis,true)])
    }
}
