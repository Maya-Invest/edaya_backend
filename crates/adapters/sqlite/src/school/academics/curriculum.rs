use crate::{Sql, Store, common::encode};
use edaya_school::domain::{academics::catalog::Grade, *};

use edaya_school::domain::academics::{
    curriculum::Category,
    teaching::{ClassSubject, Subject},
};
use edaya_school::ports::academics::Curriculum;

impl<D: Sql> Curriculum for Store<D> {
    fn categories(&self) -> Result<Vec<Category>> {
        self.query("SELECT doc FROM subject_categories ORDER BY rowid", &[])
    }
    fn save_category(&self, v: &Category) -> Result<()> {
        self.0.execute("INSERT INTO subject_categories(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn remove_category(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM subject_categories WHERE id=?", &[id])
    }
    fn category_has_subjects(&self, id: &str) -> Result<bool> {
        Ok(!self
            .0
            .documents(
                "SELECT id AS doc FROM subjects WHERE doc->>'$.categoryId'=? LIMIT 1",
                &[id],
            )?
            .is_empty())
    }
    fn save_level(&self, v: &Grade) -> Result<()> {
        self.0.execute("INSERT INTO grade_levels(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])?;
        self.0.execute("UPDATE classes SET doc=json_set(doc,'$.gradeOrder',CAST(? AS INTEGER)) WHERE doc->>'$.gradeLevelId'=?",&[&v.order.to_string(),v.id.as_str()])
    }
    fn level_in_use(&self, g: &GradeId) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM subjects WHERE doc->>'$.gradeLevelId'=?1) OR EXISTS(SELECT 1 FROM classes WHERE doc->>'$.gradeLevelId'=?1) OR EXISTS(SELECT 1 FROM report_modules WHERE doc->>'$.gradeLevelId'=?1)
 OR EXISTS(SELECT 1 FROM fee_catalog f,json_each(f.doc,'$.autoBilling.gradeLevelIds') g WHERE f.doc->>'$.autoBilling.mode'='matching' AND g.value=?1)",&[g.as_str()])?.is_empty())
    }
    fn delete_level(&self, g: &GradeId) -> Result<()> {
        self.0
            .execute("DELETE FROM grade_levels WHERE id=?", &[g.as_str()])
    }
    fn write_class(&self, v: &Class) -> Result<()> {
        let (class, label, id) = crate::school::read_models::directory::class_row(v)?;
        self.0.execute(
            "INSERT INTO classes(doc,label_key,id_key) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc,label_key=excluded.label_key",
            &[&encode(class)?, &label, &id],
        )
    }
    fn class_in_use(&self, id: &ClassId) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM enrollments WHERE class=?1)
 OR EXISTS(SELECT 1 FROM class_subjects WHERE class=?1)
 OR EXISTS(SELECT 1 FROM resource_allocations WHERE class=?1) OR EXISTS(SELECT 1 FROM lessons WHERE class=?1)
 OR EXISTS(SELECT 1 FROM attendance_sheets WHERE class=?1)
 OR EXISTS(SELECT 1 FROM assessment_events WHERE class=?1)
 OR EXISTS(SELECT 1 FROM incidents WHERE class=?1)
 OR EXISTS(SELECT 1 FROM teacher_assignments WHERE class=?1)
 OR EXISTS(SELECT 1 FROM staff_assignments WHERE class=?1)
 OR EXISTS(SELECT 1 FROM teacher_corrections WHERE class=?1)
 OR EXISTS(SELECT 1 FROM feedback_targets WHERE class=?1)
 OR EXISTS(SELECT 1 FROM calendar_events WHERE doc->>'$.scopeKind'='class_group' AND doc->>'$.scopeId'=?1)",&[id.as_str()])?.is_empty())
    }
    fn delete_class(&self, id: &ClassId) -> Result<()> {
        self.0
            .execute("DELETE FROM classes WHERE id=?", &[id.as_str()])
    }
    fn class_placements(&self, id: &ClassId) -> Result<Vec<Enrollment>> {
        self.query("SELECT doc FROM enrollments WHERE class=?", &[id.as_str()])
    }
    fn subject_row(&self, id: &AcademicSubjectId) -> Result<Option<Subject>> {
        Ok(self
            .query("SELECT doc FROM subjects WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn delete_subject(&self, id: &AcademicSubjectId) -> Result<()> {
        self.0
            .execute("DELETE FROM subjects WHERE id=?", &[id.as_str()])
    }
    fn subject_offerings(&self, id: &AcademicSubjectId) -> Result<Vec<ClassSubject>> {
        self.query(
            "SELECT doc FROM class_subjects WHERE subject=?",
            &[id.as_str()],
        )
    }
    fn offering_row(&self, id: &OfferingId) -> Result<Option<ClassSubject>> {
        Ok(self
            .query("SELECT doc FROM class_subjects WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn offering_in_use(&self, id: &OfferingId) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM subject_enrollments WHERE offering=?1) OR EXISTS(SELECT 1 FROM assessment_events WHERE doc->>'$.classSubjectId'=?1)
 OR EXISTS(SELECT 1 FROM schedules WHERE offering=?1) OR EXISTS(SELECT 1 FROM staff_assignments WHERE offering=?1) OR EXISTS(SELECT 1 FROM teacher_assignments WHERE offering=?1)
 OR EXISTS(SELECT 1 FROM class_subject_matters WHERE doc->>'$.classSubjectId'=?1) OR EXISTS(SELECT 1 FROM lessons WHERE doc->>'$.classSubjectId'=?1)",&[id.as_str()])?.is_empty())
    }
    fn insert_offering(&self, v: &ClassSubject) -> Result<()> {
        self.0
            .execute("INSERT INTO class_subjects(doc) VALUES(?)", &[&encode(v)?])
    }
    fn delete_offering(&self, id: &OfferingId) -> Result<()> {
        self.0
            .execute("DELETE FROM class_subjects WHERE id=?", &[id.as_str()])
    }
    fn future_assessments(&self, id: &OfferingId, at: Instant) -> Result<bool> {
        Ok(!self.0.documents("SELECT a.id AS doc FROM assessment_events a LEFT JOIN lessons l ON a.doc->>'$.lessonSessionId'=l.id WHERE a.doc->>'$.classSubjectId'=? AND julianday(coalesce(a.doc->>'$.dueAt',a.doc->>'$.startsAt',l.doc->>'$.startsAt'))>=julianday(?) LIMIT 1",&[id.as_str(),&at.to_rfc3339()])?.is_empty())
    }
    fn protected_lesson(&self, id: &LessonId) -> Result<bool> {
        Ok(!self.0.documents("SELECT 'true' AS doc WHERE EXISTS(SELECT 1 FROM attendance_marks WHERE sheet='lesson:'||?1)
 OR EXISTS(SELECT 1 FROM class_subject_progress WHERE lesson=?1) OR EXISTS(SELECT 1 FROM assessment_events WHERE doc->>'$.lessonSessionId'=?1)
 OR EXISTS(SELECT 1 FROM incidents WHERE lesson=?1) OR EXISTS(SELECT 1 FROM staff_assignments WHERE lesson=?1)
 OR EXISTS(SELECT 1 FROM teacher_corrections WHERE target=?1 OR target='lesson:'||?1 OR doc->>'$.lessonSessionId'=?1)",&[id.as_str()])?.is_empty())
    }
}
