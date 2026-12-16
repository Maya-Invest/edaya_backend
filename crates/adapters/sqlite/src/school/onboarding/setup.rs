use crate::{Sql, Store, common::encode};
use edaya_school::domain::people::intake;
use edaya_school::domain::{
    academics::catalog::{Period, StaffMember},
    onboarding::{curriculum::Structure, *},
    *,
};
use edaya_school::ports::{
    onboarding::{Local, Setup},
    people::StaffWrites,
};

impl<D: Sql> Store<D> {
    /// Only the private setup handler may enter a previously empty database.
    pub fn for_setup(db: D, school: &SchoolId) -> Result<Self> {
        let db = Self(db, None);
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
        crate::school::communications::announcements::seed(&self.0, school)?;
        crate::school::access::permissions::seed(&self.0, school)?;
        for role in intake::default_roles(&school.id, school.created_at) {
            edaya_school::ports::people::Intake::save_label(self, intake::LabelKind::Role, &role)?;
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
            &g.classes.iter().map(crate::school::read_models::directory::class_row).collect::<Result<Vec<_>>>()?,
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
        crate::school::access::permissions::preset(self, staff, year, preset)
    }
}
