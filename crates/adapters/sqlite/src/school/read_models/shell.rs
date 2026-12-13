use crate::{Sql, Store, common::encode};
use edaya_school::domain::{
    academics::catalog::{Grade, Period, PeriodDefinition, StaffMember},
    *,
};

use edaya_school::ports::read_models::{Population, StaffCatalog};
use std::collections::BTreeMap;

impl<D: Sql> StaffCatalog for Store<D> {
    fn staff(&self, id: &ActorId) -> Result<Option<StaffMember>> {
        Ok(self
            .query("SELECT doc FROM staff_members WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn periods(&self) -> Result<Vec<Period>> {
        self.query("SELECT doc FROM academic_periods ORDER BY rowid", &[])
    }
    fn definitions(&self) -> Result<Vec<PeriodDefinition>> {
        self.query("SELECT doc FROM period_definitions ORDER BY rowid", &[])
    }
    fn grades(&self) -> Result<Vec<Grade>> {
        self.query("SELECT doc FROM grade_levels ORDER BY rowid", &[])
    }
    fn classes(&self) -> Result<Vec<Class>> {
        self.query("SELECT doc FROM classes ORDER BY rowid", &[])
    }
    fn totals(&self) -> Result<Population> {
        let (students,guardians,staff,teachers)=self.query("SELECT json_array((SELECT count(*) FROM students),
            (SELECT count(*) FROM guardians),(SELECT count(*) FROM staff_members WHERE json_extract(doc,'$.accountKind')='human'),
            (SELECT count(*) FROM teachers)) AS doc",&[])?.pop().ok_or(Error::Storage)?;
        Ok(Population {
            students,
            guardians,
            staff,
            teachers,
        })
    }
    fn active_counts(&self, ids: &[ClassId]) -> Result<BTreeMap<String, u64>> {
        self.query(
            "SELECT coalesce(json_group_object(class,n),'{}') AS doc FROM (
            SELECT class,count(*) AS n FROM enrollments WHERE status='active'
            AND class IN (SELECT value FROM json_each(?)) GROUP BY class)",
            &[&encode(&ids)?],
        )?
        .pop()
        .ok_or(Error::Storage)
    }
}
