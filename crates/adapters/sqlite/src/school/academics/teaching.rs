use crate::{Sql, Store, common::encode};
use edaya_school::domain::{ActorId, OfferingId, Result, YearId};

use edaya_school::domain::academics::teaching::*;
use edaya_school::ports::academics::TeachingReads;

impl<D: Sql> TeachingReads for Store<D> {
    fn teachers(&self, id: Option<&ActorId>) -> Result<Vec<Teacher>> {
        if let Some(id) = id {
            self.query("SELECT doc FROM teachers WHERE id=?", &[id.as_str()])
        } else {
            self.query("SELECT doc FROM teachers ORDER BY rowid", &[])
        }
    }
    fn assignments(
        &self,
        teacher: Option<&ActorId>,
        year: Option<&YearId>,
    ) -> Result<Vec<Assignment>> {
        match (teacher, year) {
            (Some(id), Some(y)) => self.query(
                "SELECT doc FROM teacher_assignments WHERE teacher=? AND year=? ORDER BY rowid",
                &[id.as_str(), y.as_str()],
            ),
            (Some(id), None) => self.query(
                "SELECT doc FROM teacher_assignments WHERE teacher=? ORDER BY rowid",
                &[id.as_str()],
            ),
            (None, Some(y)) => self.query(
                "SELECT doc FROM teacher_assignments WHERE year=? ORDER BY rowid",
                &[y.as_str()],
            ),
            (None, None) => self.query("SELECT doc FROM teacher_assignments ORDER BY rowid", &[]),
        }
    }
    fn program(&self, year: Option<&YearId>) -> Result<Program> {
        match year {
            Some(y) => Ok(Program {
                subjects: self.query("SELECT doc FROM subjects WHERE year=? ORDER BY rowid", &[y.as_str()])?,
                offerings: self.query(
                    "SELECT o.doc FROM classes c JOIN class_subjects o ON o.class=c.id
                     WHERE c.year=? ORDER BY o.rowid",
                    &[y.as_str()],
                )?,
            }),
            None => Ok(Program {
                subjects: self.query("SELECT doc FROM subjects ORDER BY rowid", &[])?,
                offerings: self.query(
                    "SELECT o.doc FROM class_subjects o JOIN classes c ON c.id=o.class ORDER BY o.rowid",
                    &[],
                )?,
            }),
        }
    }
    fn teacher_offerings(&self, ids: &[OfferingId]) -> Result<Vec<AssignedSubject>> {
        self.query("SELECT json_object('offering',o.id,'class',o.class,'year',c.year,'grade',c.doc->>'$.gradeLevelId','subject',o.subject) AS doc FROM class_subjects o JOIN classes c ON c.id=o.class WHERE o.id IN (SELECT value FROM json_each(?))",&[&encode(&ids)?])
    }
}

impl<D: Sql> edaya_school::ports::academics::TeachingWrites for Store<D> {
    fn insert_teacher(&self, teacher: &Teacher) -> Result<()> {
        self.0
            .execute("INSERT INTO teachers(doc) VALUES(?)", &[&encode(teacher)?])
    }
    fn update_teacher(&self, teacher: &Teacher) -> Result<()> {
        self.0.execute(
            "UPDATE teachers SET doc=? WHERE id=?",
            &[&encode(teacher)?, teacher.id.as_str()],
        )
    }
    fn teacher_profile_dependency(&self, id: &ActorId) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM teacher_absences WHERE teacher=?1) OR EXISTS(SELECT 1 FROM teacher_annual_profiles WHERE teacher=?1) OR EXISTS(SELECT 1 FROM feedback_targets WHERE doc->>'$.teacherId'=?1)",&[id.as_str()])?.is_empty())
    }
    fn delete_teacher(&self, id: &ActorId) -> Result<()> {
        self.0.execute(
            "DELETE FROM profiles WHERE kind='teacher' AND actor=?",
            &[id.as_str()],
        )?;
        self.0
            .execute("DELETE FROM teachers WHERE id=?", &[id.as_str()])
    }
    fn assignment(&self, id: &str) -> Result<Option<Assignment>> {
        Ok(self
            .query("SELECT doc FROM teacher_assignments WHERE id=?", &[id])?
            .pop())
    }
    fn save_assignment(&self, row: &Assignment) -> Result<()> {
        self.0.execute("INSERT INTO teacher_assignments(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(row)?])
    }
    fn delete_assignment(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM teacher_assignments WHERE id=?", &[id])
    }
}
