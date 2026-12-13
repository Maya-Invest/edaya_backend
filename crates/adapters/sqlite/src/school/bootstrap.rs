use super::{
    access, communications,
    read_models::{directory, profiles},
};

#[cfg(feature = "demo-history")]
use crate::fixtures;
use crate::{
    Sql,
    common::{delivery, encode},
};
use edaya_school::domain::{academics::catalog::*, people::family::*, *};
use serde::Deserialize;

/// Import a complete initial school into an empty schema, inside a transaction.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InitialSchool {
    #[cfg(feature = "demo-history")]
    pub(crate) history: Option<fixtures::History>,
    #[serde(default)]
    deliveries: Vec<edaya_school::domain::notifications::delivery::Delivery>,
    #[serde(default)]
    pub(crate) enrollments: Vec<Enrollment>,
    #[serde(default)]
    reports: Vec<edaya_school::domain::reporting::results::Report>,
    pub school: School,
    pub(crate) years: Vec<AcademicYear>,
    #[serde(default)]
    pub(crate) guardians: Vec<Guardian>,
    #[serde(default)]
    links: Vec<GuardianLink>,
    pub(crate) profiles: Vec<Profile>,
    #[serde(default)]
    pub(crate) staff: Vec<StaffMember>,
    #[serde(default)]
    pub(crate) lessons: Vec<edaya_school::domain::timetable::calendar::LessonSession>,
    #[serde(default)]
    staff_assignments: Vec<edaya_school::domain::people::staff::Assignment>,
    #[serde(default)]
    pub(crate) grades: Vec<Grade>,
    #[serde(default)]
    pub(crate) periods: Vec<Period>,
    #[serde(default)]
    definitions: Vec<PeriodDefinition>,
    pub(crate) classes: Vec<Class>,
    pub(crate) students: Vec<Student>,
    #[serde(default)]
    pub(crate) teachers: Vec<edaya_school::domain::academics::teaching::Teacher>,
    #[serde(default)]
    assignments: Vec<edaya_school::domain::academics::teaching::Assignment>,
    #[serde(default)]
    subjects: Vec<edaya_school::domain::academics::teaching::Subject>,
    #[serde(default, rename = "classSubjects")]
    pub(crate) class_subjects: Vec<edaya_school::domain::academics::teaching::ClassSubject>,
}

impl InitialSchool {
    fn load_enrollments(&self, db: &impl Sql) -> Result<()> {
        #[cfg(feature = "demo-history")]
        if let Some(history) = &self.history {
            return history.load(db, self);
        }
        for row in &self.enrollments {
            if !self
                .classes
                .iter()
                .any(|c| c.id == row.class_group_id && c.academic_year_id == row.academic_year_id)
            {
                return Err(Error::Forbidden);
            }
            db.execute("INSERT INTO enrollments(doc) VALUES(?)", &[&encode(row)?])?;
        }
        Ok(())
    }
    pub fn initialize(&self, db: &impl Sql) -> Result<()> {
        if self.guardians.iter().any(|g| g.school_id != self.school.id)
            || self.years.iter().any(|y| y.school_id != self.school.id)
            || self.profiles.iter().any(|p| p.school_id != self.school.id)
            || self.students.iter().any(|s| s.school_id != self.school.id)
            || self.classes.iter().any(|c| c.school_id != self.school.id)
        {
            return Err(Error::Forbidden);
        }
        db.execute(
            "INSERT INTO school(slot,doc) VALUES(1,?)",
            &[&encode(&self.school)?],
        )?;
        communications::announcements::seed(db, &self.school)?;
        access::permissions::seed(db, &self.school)?;
        for row in &self.deliveries {
            if row.message.summary.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            delivery::seed(db, row)?;
        }
        for year in &self.years {
            db.execute("INSERT INTO years(doc) VALUES (?)", &[&encode(year)?])?;
        }
        for row in &self.staff {
            if row.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute("INSERT INTO staff_members(doc) VALUES(?)", &[&encode(row)?])?;
        }
        for row in &self.grades {
            if row.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute("INSERT INTO grade_levels(doc) VALUES(?)", &[&encode(row)?])?;
        }
        for row in &self.periods {
            if row.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute(
                "INSERT INTO academic_periods(doc) VALUES(?)",
                &[&encode(row)?],
            )?;
        }
        for row in &self.definitions {
            if row.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute(
                "INSERT INTO period_definitions(doc) VALUES(?)",
                &[&encode(row)?],
            )?;
        }
        for p in &self.profiles {
            db.execute("INSERT INTO profiles(doc) VALUES (?)", &[&encode(p)?])?;
        }
        for c in &self.classes {
            let (class, label, id) = directory::class_row(c)?;
            db.execute(
                "INSERT INTO classes(doc,label_key,id_key) VALUES (?,?,?)",
                &[&encode(class)?, &label, &id],
            )?;
        }
        for row in &self.teachers {
            if row.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute("INSERT INTO teachers(doc) VALUES(?)", &[&encode(row)?])?;
        }
        for row in &self.subjects {
            if row.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute("INSERT INTO subjects(doc) VALUES(?)", &[&encode(row)?])?;
        }
        for row in &self.class_subjects {
            db.execute(
                "INSERT INTO class_subjects(doc) VALUES(?)",
                &[&encode(row)?],
            )?;
        }
        for row in &self.lessons {
            if row.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute("INSERT INTO lessons(doc) VALUES(?)", &[&encode(row)?])?;
        }
        for row in &self.staff_assignments {
            db.execute(
                "INSERT INTO staff_assignments(doc) VALUES(?)",
                &[&encode(row)?],
            )?;
        }
        for row in &self.assignments {
            db.execute(
                "INSERT INTO teacher_assignments(doc) VALUES(?)",
                &[&encode(row)?],
            )?;
        }
        for s in &self.students {
            directory::write_student(db, s, false)?;
        }
        self.load_enrollments(db)?;
        for row in &self.reports {
            if !self
                .periods
                .iter()
                .any(|p| p.id == row.period_id && p.academic_year_id == row.academic_year_id)
                || !self.classes.iter().any(|c| {
                    c.id == row.class_group_id && c.academic_year_id == row.academic_year_id
                })
            {
                return Err(Error::Forbidden);
            }
            db.execute("INSERT INTO report_cards(doc) VALUES(?)", &[&encode(row)?])?;
        }
        for g in &self.guardians {
            profiles::save_guardian(db, g, false)?;
        }
        for link in &self.links {
            if link.school_id != self.school.id {
                return Err(Error::Forbidden);
            }
            db.execute(
                "INSERT INTO guardian_links(doc) VALUES (?)",
                &[&encode(link)?],
            )?;
        }
        Ok(())
    }
}
