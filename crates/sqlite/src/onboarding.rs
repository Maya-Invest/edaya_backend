use super::{Sql, Store, encode, platform::PlatformStore};
use edaya_application::{
    link::Local,
    onboarding::{Admissions, Setup},
    staff::StaffWrites,
};
use edaya_domain::{
    catalog::{Period, StaffMember},
    integration::Client,
    onboarding::{curriculum::Structure, *},
    platform::Tenant,
    *,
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

impl<D: Sql> Store<D> {
    /// Only the private setup handler may enter a previously empty database.
    pub fn for_setup(db: D, school: &SchoolId) -> Result<Self> {
        let db = Self(db);
        if db.initialized()?.is_some_and(|s| &s.id != school) {
            return Err(Error::Forbidden);
        }
        Ok(db)
    }
    fn batch<T: serde::Serialize>(&self, statement: &str, rows: &[T]) -> Result<()> {
        for chunk in rows.chunks(64) {
            self.0.execute(statement, &[&encode(&chunk)?])?;
        }
        Ok(())
    }
}
impl<D: Sql> Setup for Store<D> {
    fn initialized(&self) -> Result<Option<School>> {
        Ok(self
            .query("SELECT doc FROM school WHERE slot=1", &[])?
            .pop())
    }
    fn create(
        &self,
        school: &School,
        owner: &StaffMember,
        profile: &Profile,
        plan: &Admission,
    ) -> Result<()> {
        self.0.execute(
            "INSERT INTO school(slot,doc) VALUES(1,?)",
            &[&encode(school)?],
        )?;
        self.0.execute(
            "INSERT INTO school_origin(slot,reservation) VALUES(1,?)",
            &[&plan.id],
        )?;
        crate::communications::seed(&self.0, school)?;
        crate::access::seed(&self.0, school)?;
        for role in intake::default_roles(&school.id, school.created_at) {
            edaya_application::intake::Intake::save_label(self, intake::LabelKind::Role, &role)?;
        }
        self.store_member(owner)?;
        self.link_profile(profile, false)
    }
    fn original_admission(&self) -> Result<Option<String>> {
        Ok(self
            .0
            .documents(
                "SELECT reservation AS doc FROM school_origin WHERE slot=1",
                &[],
            )?
            .pop())
    }
    fn receipt(&self, plan: &Admission, request: &str) -> Result<Option<Provisioned>> {
        let row:Option<(String,Provisioned)>=self.query("SELECT json_array(digest,json(result)) AS doc FROM provisioning_receipts WHERE subject=? AND request=?",&[plan.subject.as_str(),request])?.pop();
        match row {
            Some((digest, r)) if digest == plan.digest => Ok(Some(r)),
            Some(_) => Err(replay_conflict()),
            None => Ok(None),
        }
    }
    fn record(&self, plan: &Admission, request: &str, result: &Provisioned) -> Result<()> {
        self.0.execute(
            "INSERT INTO provisioning_receipts(subject,request,digest,result) VALUES(?,?,?,?)",
            &[
                plan.subject.as_str(),
                request,
                &plan.digest,
                &encode(result)?,
            ],
        )
    }
    fn save_calendar(&self, year: &AcademicYear, periods: &[Period]) -> Result<()> {
        self.0.execute(
            "INSERT INTO years(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(year)?],
        )?;
        self.batch("INSERT INTO academic_periods(doc) SELECT value FROM json_each(?) WHERE true ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",periods)
    }
    fn install(&self, g: &Structure) -> Result<()> {
        self.batch(
            "INSERT INTO academic_disciplines(doc) SELECT value FROM json_each(?)",
            &g.disciplines,
        )?;
        self.batch(
            "INSERT INTO subject_categories(doc) SELECT value FROM json_each(?)",
            &g.categories,
        )?;
        self.batch(
            "INSERT INTO grade_scales(doc) SELECT value FROM json_each(?)",
            &g.scales,
        )?;
        self.batch(
            "INSERT INTO grade_levels(doc) SELECT value FROM json_each(?)",
            &g.grades,
        )?;
        self.batch(
            "INSERT INTO report_modules(doc) SELECT value FROM json_each(?)",
            &g.modules,
        )?;
        self.batch(
            "INSERT INTO subjects(doc) SELECT value FROM json_each(?)",
            &g.subjects,
        )?;
        self.batch(
            "INSERT INTO subject_matters(doc) SELECT value FROM json_each(?)",
            &g.matters,
        )?;
        self.batch(
            "INSERT INTO classes(doc,label_key,id_key) SELECT value->'$[0]',value->>'$[1]',value->>'$[2]' FROM json_each(?)",
            &g.classes.iter().map(crate::directory::class_row).collect::<Result<Vec<_>>>()?,
        )?;
        self.batch(
            "INSERT INTO class_subjects(doc) SELECT value FROM json_each(?)",
            &g.offerings,
        )?;
        self.batch(
            "INSERT INTO class_subject_matters(doc) SELECT value FROM json_each(?)",
            &g.progress,
        )?;
        Ok(())
    }
    fn apply_preset(&self, staff: &StaffMember, year: &YearId, preset: &Preset) -> Result<()> {
        crate::access::preset(self, staff, year, preset)
    }
}
