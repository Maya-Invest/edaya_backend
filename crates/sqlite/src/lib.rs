#![forbid(unsafe_code)]
//! One database per school. One statement dialect for native SQLite and DO SQL.
mod access;
mod communications;
mod curriculum;
mod documents;
mod feedback;
mod files;
mod finance;
pub mod identity;
mod imports;
mod intake;
mod scheduling;
mod school_life;
use edaya_application::{
    Profiles,
    placement::{Placements, Rosters},
};
use edaya_domain::{catalog::*, family::*, *};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const SCHEMA: &str = concat!(
    include_str!("languages.sql"),
    "\n",
    include_str!("schema.sql"),
    "\n",
    include_str!("delivery.sql"),
    "\n",
    include_str!("finance.sql"),
    "\n",
    include_str!("conversation.sql"),
    "\n",
    include_str!("imports.sql")
);

/// A transaction-scoped driver. Every query returns a single text column named doc.
pub trait Sql {
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()>;
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>>;
}

pub struct Store<D>(D);
fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| Error::Storage)
}
impl<D: Sql> Store<D> {
    pub fn open(db: D, school: &SchoolId) -> Result<Self> {
        let store = Self(db);
        let owner = store
            .0
            .documents("SELECT school_id AS doc FROM school WHERE slot=1", &[])?;
        if owner.first().map(String::as_str) != Some(school.as_str()) {
            return Err(Error::Forbidden);
        }
        Ok(store)
    }

    fn query<T: DeserializeOwned>(&self, sql: &str, args: &[&str]) -> Result<Vec<T>> {
        self.0
            .documents(sql, args)?
            .into_iter()
            .map(|doc| serde_json::from_str(&doc).map_err(|_| Error::Storage))
            .collect()
    }
    fn one<T: DeserializeOwned>(&self, sql: &str, id: &str) -> Result<T> {
        self.query(sql, &[id])?.pop().ok_or(Error::Forbidden)
    }
}

impl<D: Sql> Profiles for Store<D> {
    fn guardian(&self, id: &ActorId) -> Result<Guardian> {
        self.one("SELECT doc FROM guardians WHERE id=?", id.as_str())
    }
    fn linked(&self, id: &ActorId) -> Result<Vec<StudentId>> {
        self.query("SELECT json_quote(student) AS doc FROM guardian_links WHERE guardian=? ORDER BY student",&[id.as_str()])
    }
    fn profiles(&self, subject: &SubjectId) -> Result<Vec<Profile>> {
        self.query(
            "SELECT doc FROM profiles WHERE subject=?",
            &[subject.as_str()],
        )
    }
    fn has_year(&self, id: &YearId) -> Result<bool> {
        Ok(!self
            .0
            .documents("SELECT id AS doc FROM years WHERE id=?", &[id.as_str()])?
            .is_empty())
    }
}
impl<D: Sql> Placements for Store<D> {
    fn class(&self, id: &ClassId) -> Result<Class> {
        self.one("SELECT doc FROM classes WHERE id=?", id.as_str())
    }
    fn student(&self, id: &StudentId) -> Result<Student> {
        self.one("SELECT doc FROM students WHERE id=?", id.as_str())
    }
    fn enrollment(&self, id: &EnrollmentId) -> Result<Option<Enrollment>> {
        Ok(self
            .query("SELECT doc FROM enrollments WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn history(&self, student: &StudentId) -> Result<Vec<Enrollment>> {
        self.query(
            "SELECT doc FROM enrollments WHERE student=? ORDER BY ordinal",
            &[student.as_str()],
        )
    }
    fn occupancy(&self, class: &ClassId) -> Result<u32> {
        self.one("SELECT CAST(count(*) AS TEXT) AS doc FROM enrollments WHERE class=? AND status='active'",class.as_str())
    }
    fn insert(&self, e: &Enrollment) -> Result<()> {
        self.0
            .execute("INSERT INTO enrollments(doc) VALUES (?)", &[&encode(e)?])
    }
    fn update(&self, e: &Enrollment) -> Result<()> {
        self.0.execute(
            "UPDATE enrollments SET doc=? WHERE id=?",
            &[&encode(e)?, e.id.as_str()],
        )
    }
}
impl<D: Sql> Rosters for Store<D> {
    fn roster_class(&self, id: &ClassId) -> Result<Class> {
        self.class(id)
    }
    fn active_students(&self, id: &ClassId) -> Result<Vec<Student>> {
        self.query("SELECT s.doc AS doc FROM enrollments e JOIN students s ON s.id=e.student WHERE e.class=? AND e.status='active' ORDER BY e.rowid",&[id.as_str()])
    }
}

/// Import a complete initial school into an empty schema, inside a transaction.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InitialSchool {
    #[cfg(feature = "demo-history")]
    history: Option<fixtures::History>,
    #[serde(default)]
    deliveries: Vec<edaya_domain::delivery::Delivery>,
    #[serde(default)]
    enrollments: Vec<Enrollment>,
    #[serde(default)]
    reports: Vec<edaya_domain::results::Report>,
    pub school: School,
    years: Vec<AcademicYear>,
    #[serde(default)]
    guardians: Vec<Guardian>,
    #[serde(default)]
    links: Vec<GuardianLink>,
    profiles: Vec<Profile>,
    #[serde(default)]
    staff: Vec<StaffMember>,
    #[serde(default)]
    lessons: Vec<edaya_domain::calendar::LessonSession>,
    #[serde(default)]
    staff_assignments: Vec<edaya_domain::staff::Assignment>,
    #[serde(default)]
    grades: Vec<Grade>,
    #[serde(default)]
    periods: Vec<Period>,
    #[serde(default)]
    definitions: Vec<PeriodDefinition>,
    classes: Vec<Class>,
    students: Vec<Student>,
    #[serde(default)]
    teachers: Vec<edaya_domain::teaching::Teacher>,
    #[serde(default)]
    assignments: Vec<edaya_domain::teaching::Assignment>,
    #[serde(default)]
    subjects: Vec<edaya_domain::teaching::Subject>,
    #[serde(default, rename = "classSubjects")]
    class_subjects: Vec<edaya_domain::teaching::ClassSubject>,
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
        communications::seed(db, &self.school)?;
        access::seed(db, &self.school)?;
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
mod academic;
mod accounts;
mod assessments;
mod attendance;
mod calendar;
mod claims;
mod conversation;
mod corrections;
mod dashboard;
mod delivery;
#[cfg(feature = "demo-history")]
pub mod demo;
mod directory;
mod dispatch;
mod family;
#[cfg(feature = "demo-history")]
mod fixtures;
mod grading;
mod incidents;
mod integration;
mod invitation;
mod link;
mod logbook;
mod messaging;
mod notifications;
mod onboarding;
mod people;
pub mod platform;
pub mod projection;
mod records;
mod register;
mod reports;
mod results;
mod shell;
mod staff;
mod support;

use sha2::{Digest, Sha256};

fn digest(value: &impl Serialize) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(encode(value)?.as_bytes())))
}
mod home;
mod participation;
mod profiles;
mod teaching;
