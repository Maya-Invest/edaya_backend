//! A demo marker and its data commit in the same object-local transaction.
//! A tenant name or a predictable school id alone never authorizes a reset.
use crate::{InitialSchool, SCHEMA, Sql, common::encode};
use edaya_school::domain::{Error, Result, SubjectId};
use serde::{Deserialize, Serialize};

use edaya_platform::domain::Tenant;
use serde_json::{Value, json};

pub const IDS: [&str; 2] = ["sch-edaya-ci-cocody", "sch-edaya-central"];
pub const MARKERS: &str = "CREATE TABLE IF NOT EXISTS demo_seeds(
 school TEXT PRIMARY KEY, cohort TEXT NOT NULL, recipe TEXT NOT NULL)";

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Seed,
    Reset,
    Verify,
}

#[derive(Deserialize, Serialize)]
pub struct Plan {
    pub action: Action,
    pub cohort: String,
    pub recipe: String,
}

fn conflict(code: &'static str) -> Error {
    Error::Conflict(code, "Check the staging demo and account mapping".into())
}

impl Plan {
    // Called both during preflight and again inside each write transaction.
    fn existing(&self, db: &impl Sql, id: &str, occupied: bool) -> Result<bool> {
        if !IDS.contains(&id) {
            return Err(Error::Forbidden);
        }
        let rows = db.documents(
            "SELECT CASE WHEN cohort=? AND recipe=? THEN 'match' ELSE 'changed' END AS doc FROM demo_seeds WHERE school=?",
            &[&self.cohort,&self.recipe,id],
        )?;
        if rows.is_empty() {
            return match (occupied, self.action) {
                (true, _) => Err(conflict("demo_unmanaged_school")),
                (false, Action::Seed) => Ok(false),
                _ => Err(conflict("demo_not_seeded")),
            };
        }
        if !occupied {
            return Err(conflict("demo_missing_school"));
        }
        if self.action != Action::Reset && rows[0] != "match" {
            return Err(conflict("demo_mapping_changed"));
        }
        Ok(true)
    }

    fn mark(&self, db: &impl Sql, id: &str) -> Result<()> {
        db.execute(
            "INSERT INTO demo_seeds(school,cohort,recipe) VALUES(?,?,?)
            ON CONFLICT(school) DO UPDATE SET cohort=excluded.cohort,recipe=excluded.recipe",
            &[id, &self.cohort, &self.recipe],
        )
    }

    pub fn platform(
        &self,
        db: &impl Sql,
        tenants: &[Tenant; 2],
        subjects: &[String; 3],
        preflight: bool,
    ) -> Result<()> {
        for (i, tenant) in tenants.iter().enumerate() {
            let id = tenant.id.as_str();
            if id != IDS[i]
                || tenant.owner_subject_id.as_ref().map(SubjectId::as_str) != Some(&subjects[0])
            {
                return Err(Error::Forbidden);
            }
            let occupied = !db
                .documents("SELECT '1' AS doc FROM tenants WHERE id=?", &[id])?
                .is_empty();
            let exists = self.existing(db, id, occupied)?;
            if (!exists || self.action == Action::Reset) && !db.documents(
                "SELECT '1' AS doc WHERE EXISTS(SELECT 1 FROM school_reservations WHERE school=?1)
                 OR EXISTS(SELECT 1 FROM ownership_transfers WHERE school=?1)
                 OR EXISTS(SELECT 1 FROM integrations WHERE school=?1)
                 OR EXISTS(SELECT 1 FROM support_grants WHERE school_id=?1 AND revoked_at IS NULL)
                 OR (NOT EXISTS(SELECT 1 FROM tenants WHERE id=?1) AND EXISTS(SELECT 1 FROM membership_index WHERE school=?1))",
                 &[id])?.is_empty() {
                return Err(conflict("demo_school_in_use"));
            }
            if preflight {
                continue;
            }
            let members = if i == 0 {
                &subjects[..]
            } else {
                &subjects[..1]
            };
            if !exists || self.action == Action::Reset {
                if exists {
                    for table in [
                        "language_outbox",
                        "membership_index",
                        "profile_routes",
                        "school_watermarks",
                    ] {
                        db.execute(&format!("DELETE FROM {table} WHERE school=?"), &[id])?;
                    }
                }
                let search = format!("{} {} {}", tenant.name, tenant.short_name, id).to_lowercase();
                db.execute("INSERT INTO tenants(doc,name_key,search) VALUES(?,?,?)
                    ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,name_key=excluded.name_key,search=excluded.search",
                    &[&encode(tenant)?, &tenant.name.to_lowercase(), &search])?;
                for subject in members {
                    db.execute(
                        "INSERT INTO membership_index(subject,school) VALUES(?,?)",
                        &[subject, id],
                    )?;
                }
                self.mark(db, id)?;
            }
            if db.documents("SELECT '1' AS doc FROM tenants WHERE id=? AND active=1 AND doc->>'$.ownerSubjectId'=?", &[id,&subjects[0]])?.is_empty() {
                return Err(conflict("demo_tenant_mismatch"));
            }
            for subject in members {
                if db
                    .documents(
                        "SELECT '1' AS doc FROM membership_index WHERE subject=? AND school=?",
                        &[subject, id],
                    )?
                    .is_empty()
                {
                    return Err(conflict("demo_membership_missing"));
                }
            }
        }
        Ok(())
    }

    pub fn school(&self, db: &impl Sql, seed: &InitialSchool, preflight: bool) -> Result<Value> {
        let id = seed.school.id.as_str();
        let rows = db.documents("SELECT school_id AS doc FROM school", &[])?;
        if rows.first().is_some_and(|row| row != id) {
            return Err(Error::Forbidden);
        }
        let exists = self.existing(db, id, !rows.is_empty())?;
        if preflight {
            return Ok(Value::Null);
        }
        if self.action == Action::Reset {
            // The schema declares parents before dependents. Only use identifiers
            // from the compiled school schema, never input or platform tables.
            for declaration in SCHEMA.lines().rev().filter_map(|line| {
                line.trim_start()
                    .strip_prefix("CREATE TABLE IF NOT EXISTS ")
            }) {
                let table = declaration.split('(').next().ok_or(Error::Storage)?.trim();
                if !table
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return Err(Error::Storage);
                }
                db.execute(&format!("DELETE FROM {table}"), &[])?;
            }
        }
        if !exists || self.action == Action::Reset {
            seed.initialize(db)?;
            self.mark(db, id)?;
        }
        for p in &seed.profiles {
            if db
                .documents(
                    "SELECT '1' AS doc FROM profiles WHERE subject=? AND actor=? AND kind=?",
                    &[
                        p.subject_id.as_str(),
                        p.actor_id.as_str(),
                        serde_json::to_value(p.kind)
                            .map_err(|_| Error::Storage)?
                            .as_str()
                            .ok_or(Error::Storage)?,
                    ],
                )?
                .is_empty()
            {
                return Err(conflict("demo_profile_missing"));
            }
        }
        let history = seed.history.as_ref();
        let mut counts = json!({"school":id});
        for (key, table, minimum) in [
            ("years", "years", seed.years.len()),
            ("staff", "staff_members", seed.staff.len()),
            ("teachers", "teachers", seed.teachers.len()),
            ("guardians", "guardians", seed.guardians.len()),
            ("students", "students", seed.students.len()),
            ("classes", "classes", seed.classes.len()),
            ("enrollments", "enrollments", seed.enrollments.len()),
            (
                "assessments",
                "assessment_events",
                history.map_or(0, |h| h.assessments.len()),
            ),
            (
                "reports",
                "report_cards",
                history.map_or(0, |h| h.reports.len()),
            ),
            (
                "payments",
                "fee_payments",
                history.map_or(0, |h| h.payments.len()),
            ),
        ] {
            let count = db
                .documents(
                    &format!("SELECT CAST(count(*) AS TEXT) AS doc FROM {table}"),
                    &[],
                )?
                .pop()
                .and_then(|n| n.parse::<usize>().ok())
                .ok_or(Error::Storage)?;
            if count < minimum {
                return Err(conflict("demo_incomplete"));
            }
            counts[key] = json!(count);
        }
        Ok(counts)
    }
}
