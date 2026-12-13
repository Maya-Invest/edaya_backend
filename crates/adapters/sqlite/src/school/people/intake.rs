use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ActorId, Error, Instant, Profile, Result, StudentId, YearId};

use crate::school::{
    finance::ledger::VISIBLE, read_models::records::year_grants, receipts::Receipt,
};
use edaya_school::domain::people::intake::*;
use edaya_school::ports::{
    people::{Intake, Registry},
    read_models::YearScopes,
};

fn labels(k: LabelKind) -> &'static str {
    match k {
        LabelKind::Discipline => "academic_disciplines",
        LabelKind::Placement => "placement_statuses",
        LabelKind::Role => "staff_roles",
    }
}

fn people(g: Group) -> &'static str {
    match g {
        Group::Staff => "staff_members",
        Group::Teachers => "teachers",
        Group::Students => "students",
        Group::Guardians => "guardians",
    }
}

fn receipt(p: &Profile, q: &Correct) -> Result<Receipt> {
    Receipt::new(p, "correctHumanIdentifier", &q.request_id, q)
}

impl<D: Sql> Intake for Store<D> {
    fn labels(&self, k: LabelKind, id: Option<&str>) -> Result<Vec<Label>> {
        let table = labels(k);
        match id {
            Some(id) => self.query(&format!("SELECT doc FROM {table} WHERE id=?"), &[id]),
            None => self.query(&format!("SELECT doc FROM {table} ORDER BY rowid"), &[]),
        }
    }
    fn save_label(&self, k: LabelKind, v: &Label) -> Result<()> {
        self.0.execute(
            &format!(
                "INSERT INTO {}(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
                labels(k)
            ),
            &[&encode(v)?],
        )
    }
    fn label_in_use(&self, k: LabelKind, v: &Label) -> Result<bool> {
        let (sql, args): (&str, Vec<&str>) = match k {
            LabelKind::Discipline => (
                "SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM subjects WHERE doc->>'$.disciplineId'=?1) OR EXISTS(SELECT 1 FROM teacher_annual_profiles p,json_each(p.doc,'$.disciplineIds') d WHERE d.value=?1)",
                vec![&v.id],
            ),
            LabelKind::Placement => (
                "SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM student_annual_profiles WHERE doc->>'$.placementStatusId'=?1) OR EXISTS(SELECT 1 FROM fee_catalog f,json_each(f.doc,'$.autoBilling.placementStatusIds') d WHERE f.doc->>'$.autoBilling.mode'='matching' AND d.value=?1)",
                vec![&v.id],
            ),
            LabelKind::Role => (
                "SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM staff_members WHERE doc->>'$.profileRole' IN (?,?,?))",
                vec![&v.id, &v.name, &v.short_name],
            ),
        };
        Ok(!self.0.documents(sql, &args)?.is_empty())
    }
    fn remove_label(&self, k: LabelKind, id: &str) -> Result<()> {
        self.0
            .execute(&format!("DELETE FROM {} WHERE id=?", labels(k)), &[id])
    }
    fn student_profiles(&self, scope: &YearScopes) -> Result<Vec<StudentAnnual>> {
        self.query(
            &format!("SELECT r.doc FROM student_annual_profiles r {VISIBLE}"),
            &[&encode(&year_grants(scope))?],
        )
    }
    fn teacher_profiles(&self, years: &[YearId]) -> Result<Vec<TeacherAnnual>> {
        self.query(
            "SELECT doc FROM teacher_annual_profiles WHERE year IN (SELECT value FROM json_each(?)) ORDER BY rowid",
            &[&encode(&years)?],
        )
    }
    fn student_annual(&self, id: &StudentId, y: &YearId) -> Result<Option<StudentAnnual>> {
        Ok(self
            .query(
                "SELECT doc FROM student_annual_profiles WHERE student=? AND year=?",
                &[id.as_str(), y.as_str()],
            )?
            .pop())
    }
    fn profile_of_student(&self, id: &str) -> Result<Option<StudentAnnual>> {
        Ok(self
            .query("SELECT doc FROM student_annual_profiles WHERE id=?", &[id])?
            .pop())
    }
    fn save_student_annual(&self, v: &StudentAnnual) -> Result<()> {
        self.0.execute("INSERT INTO student_annual_profiles(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn teacher_annual(&self, id: &ActorId, y: &YearId) -> Result<Option<TeacherAnnual>> {
        Ok(self
            .query(
                "SELECT doc FROM teacher_annual_profiles WHERE teacher=? AND year=?",
                &[id.as_str(), y.as_str()],
            )?
            .pop())
    }
    fn profile_of_teacher(&self, id: &str) -> Result<Option<TeacherAnnual>> {
        Ok(self
            .query("SELECT doc FROM teacher_annual_profiles WHERE id=?", &[id])?
            .pop())
    }
    fn save_teacher_annual(&self, v: &TeacherAnnual) -> Result<()> {
        self.0.execute("INSERT INTO teacher_annual_profiles(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn remove_annual(&self, teacher: bool, id: &str) -> Result<()> {
        self.0.execute(
            if teacher {
                "DELETE FROM teacher_annual_profiles WHERE id=?"
            } else {
                "DELETE FROM student_annual_profiles WHERE id=?"
            },
            &[id],
        )
    }
    fn finance_exists(&self) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM fee_catalog) OR EXISTS(SELECT 1 FROM fee_accounts) OR EXISTS(SELECT 1 FROM fee_charges) OR EXISTS(SELECT 1 FROM fee_payments)",&[])?.is_empty())
    }
    fn human_identifier(&self, q: &Correct) -> Result<Option<(Option<String>, bool)>> {
        Ok(self.query::<(Option<String>,Option<String>)>(&format!("SELECT json_array(doc->>'$.identifier',doc->>'$.accountKind') AS doc FROM {} WHERE id=?",people(q.group)),&[&q.entity_id])?.pop().map(|(id,kind)|(id,kind.as_deref()==Some("service"))))
    }
    fn taken(&self, g: Group, id: &str, value: &str) -> Result<bool> {
        Ok(!self
            .0
            .documents(
                &format!(
                    "SELECT id AS doc FROM {} WHERE id<>? AND doc->>'$.identifier'=? LIMIT 1",
                    people(g)
                ),
                &[id, value],
            )?
            .is_empty())
    }
    fn previous_correction(&self, p: &Profile, q: &Correct) -> Result<Option<Corrected>> {
        receipt(p, q)?.read(self)
    }
    fn commit_correction(
        &self,
        p: &Profile,
        q: &Correct,
        record: &Corrected,
        at: Instant,
    ) -> Result<()> {
        match q.group {
            Group::Students => {
                let mut s = self
                    .registered_student(&StudentId::new(&record.id)?)?
                    .ok_or(Error::Forbidden)?;
                s.identifier = record.identifier.clone();
                self.update_student(&s)?;
            }
            Group::Guardians => {
                let mut g = self
                    .registered_guardian(&ActorId::new(&record.id)?)?
                    .ok_or(Error::Forbidden)?;
                g.identifier = record.identifier.clone();
                crate::school::read_models::profiles::save_guardian(&self.0, &g, true)?;
            }
            Group::Teachers | Group::Staff => {
                let table = people(q.group);
                if let Some(id) = &record.identifier {
                    self.0.execute(
                        &format!(
                            "UPDATE {table} SET doc=json_set(doc,'$.identifier',?) WHERE id=?"
                        ),
                        &[id, &record.id],
                    )?
                } else {
                    self.0.execute(
                        &format!(
                            "UPDATE {table} SET doc=json_remove(doc,'$.identifier') WHERE id=?"
                        ),
                        &[&record.id],
                    )?
                }
            }
        }
        receipt(p, q)?.write(self, p, record, &record.id, at)
    }
}
