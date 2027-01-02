use crate::{Sql, Store, common::encode};
use edaya_school::domain::{
    academics::catalog::PeriodDefinition,
    school_life::CalendarEntry,
    timetable::{calendar::LessonSession, scheduling::*},
    *,
};
use edaya_school::ports::{
    academics::TeachingReads,
    read_models::StaffCatalog,
    school_life::SchoolLife,
    timetable::{GenerationInputs, LessonReplacement, Scheduling, TeachingResources},
};

// Keep each SQL binding small and amortize the Wasm/SQLite boundary.
const BATCH: usize = 256;

impl<D: Sql> GenerationInputs for Store<D> {
    fn planning_classes(&self) -> Result<Vec<Class>> {
        self.classes()
    }
    fn planning_calendar(
        &self,
        year: &YearId,
    ) -> Result<(Vec<PeriodDefinition>, Vec<CalendarEntry>)> {
        Ok((self.definitions()?, self.calendar_events(Some(year))?))
    }
    fn teaching_resources(&self, year: &YearId) -> Result<TeachingResources> {
        Ok(TeachingResources {
            program: self.program(Some(year))?,
            assignments: self.assignments(None, None)?,
            teachers: self.teachers(None)?,
            absences: self.absences()?,
        })
    }
    fn lessons_between(&self, start: Instant, end: Instant) -> Result<Vec<LessonSession>> {
        // An ID-ordered scan walks the entire archive. Seek past completed
        // sessions first, then sort just the overlapping rows by ID.
        self.query(
            "SELECT doc FROM lessons INDEXED BY lessons_by_end
             WHERE julianday(doc->>'$.endsAt')>julianday(?1)
               AND julianday(doc->>'$.startsAt')<julianday(?2) ORDER BY id",
            &[&start.to_rfc3339(), &end.to_rfc3339()],
        )
    }
    fn assessments_between(&self, start: Instant, end: Instant) -> Result<Vec<assessments::Sheet>> {
        self.query(
            "SELECT doc FROM assessment_events INDEXED BY assessments_by_end
             WHERE julianday(doc->>'$.endsAt')>julianday(?1)
               AND julianday(doc->>'$.startsAt')<julianday(?2) ORDER BY id",
            &[&start.to_rfc3339(), &end.to_rfc3339()],
        )
    }
    fn protected_sessions(&self, ids: &[LessonId]) -> Result<Vec<LessonId>> {
        let mut protected = vec![];
        for chunk in ids.chunks(BATCH) {
            protected.extend(self.query::<LessonId>("SELECT json_quote(value) AS doc FROM json_each(?1) AS candidate WHERE
           EXISTS(SELECT 1 FROM attendance_sheets WHERE doc->>'$.lessonSessionId'=candidate.value)
        OR EXISTS(SELECT 1 FROM class_subject_progress WHERE lesson=candidate.value)
        OR EXISTS(SELECT 1 FROM assessment_events WHERE doc->>'$.lessonSessionId'=candidate.value)
        OR EXISTS(SELECT 1 FROM incidents WHERE lesson=candidate.value)
        OR EXISTS(SELECT 1 FROM staff_assignments WHERE lesson=candidate.value)
        OR EXISTS(SELECT 1 FROM resource_allocations WHERE lesson=candidate.value)
        OR EXISTS(SELECT 1 FROM teacher_workflow_states WHERE target=candidate.value)
        OR EXISTS(SELECT 1 FROM teacher_corrections WHERE target=candidate.value OR doc->>'$.lessonSessionId'=candidate.value OR snapshot->>'$.lessonSessionId'=candidate.value)",&[&encode(&chunk)?])?);
        }
        Ok(protected)
    }
}

impl<D: Sql> LessonReplacement for Store<D> {
    fn replace_generated(&self, ids: &[LessonId], rows: &[&LessonSession]) -> Result<()> {
        for chunk in ids.chunks(BATCH) {
            self.0.execute("DELETE FROM lessons WHERE id IN (SELECT value FROM json_each(?)) AND doc->>'$.timetableGenerated'=1 AND doc->>'$.status'='pending' AND doc->>'$.isException'=0",&[&encode(&chunk)?])?;
        }
        for chunk in rows.chunks(BATCH) {
            self.0.execute(
                "INSERT INTO lessons(doc) SELECT value FROM json_each(?)",
                &[&encode(&chunk)?],
            )?;
        }
        Ok(())
    }
}

impl<D: Sql> Scheduling for Store<D> {
    fn schedules(&self) -> Result<Vec<Schedule>> {
        self.query("SELECT doc FROM schedules ORDER BY id", &[])
    }
    fn schedule(&self, id: &str) -> Result<Option<Schedule>> {
        Ok(self
            .query("SELECT doc FROM schedules WHERE id=?", &[id])?
            .pop())
    }
    fn save_schedule(&self, v: &Schedule) -> Result<()> {
        self.0.execute(
            "INSERT INTO schedules(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",
            &[&encode(v)?],
        )
    }
    fn upcoming_lessons(&self, schedule: &Schedule, now: Instant) -> Result<Vec<LessonSession>> {
        self.query(
            "SELECT doc FROM lessons WHERE class=? AND doc->>'$.scheduleId'=? AND doc->>'$.status'='pending'
             AND julianday(doc->>'$.startsAt')>julianday(?) ORDER BY id",
            &[schedule.class_group_id.as_str(), &schedule.id, &now.to_rfc3339()],
        )
    }
    fn drop_lessons(&self, ids: &[LessonId]) -> Result<()> {
        for chunk in ids.chunks(BATCH) {
            self.0.execute(
                "DELETE FROM lessons WHERE id IN (SELECT value FROM json_each(?))",
                &[&encode(&chunk)?],
            )?;
        }
        Ok(())
    }
    fn drop_schedule(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM schedules WHERE id=?", &[id])
    }

    fn resources(&self) -> Result<Vec<Resource>> {
        self.query("SELECT doc FROM school_resources ORDER BY id", &[])
    }
    fn resource(&self, id: &str) -> Result<Option<Resource>> {
        Ok(self
            .query("SELECT doc FROM school_resources WHERE id=?", &[id])?
            .pop())
    }
    fn save_resource(&self, v: &Resource) -> Result<()> {
        self.0.execute("INSERT INTO school_resources(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn drop_resource(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM school_resources WHERE id=?", &[id])
    }

    fn allocations(&self) -> Result<Vec<Allocation>> {
        self.query("SELECT doc FROM resource_allocations ORDER BY id", &[])
    }
    fn resource_assignment(&self, id: &str) -> Result<Option<Allocation>> {
        Ok(self
            .query("SELECT doc FROM resource_allocations WHERE id=?", &[id])?
            .pop())
    }
    fn save_resource_assignment(&self, v: &Allocation) -> Result<()> {
        self.0.execute("INSERT INTO resource_allocations(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn drop_resource_assignment(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM resource_allocations WHERE id=?", &[id])
    }

    fn absences(&self) -> Result<Vec<Absence>> {
        self.query("SELECT doc FROM teacher_absences ORDER BY id", &[])
    }
    fn absence(&self, id: &str) -> Result<Option<Absence>> {
        Ok(self
            .query("SELECT doc FROM teacher_absences WHERE id=?", &[id])?
            .pop())
    }
    fn save_absence(&self, v: &Absence) -> Result<()> {
        self.0.execute("INSERT INTO teacher_absences(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn drop_absence(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM teacher_absences WHERE id=?", &[id])
    }
    fn scheduled_lesson(&self, id: &LessonId) -> Result<Option<LessonSession>> {
        Ok(self
            .query("SELECT doc FROM lessons WHERE id=?", &[id.as_str()])?
            .pop())
    }
    fn insert_session(&self, v: &LessonSession) -> Result<()> {
        self.0
            .execute("INSERT INTO lessons(doc) VALUES(?)", &[&encode(v)?])
    }
}
