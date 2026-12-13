use super::*;

impl<R: Notifications> Publisher<'_, R> {
    pub(super) fn attendance(&self, id: &SheetId, correction: Option<&Record>) -> Result<()> {
        const KEY: &str = "attendance.recorded";
        let Some(sheet) = self
            .repo
            .sheet(id)?
            .filter(|s| s.school_id == self.school.id)
        else {
            return Ok(());
        };
        let data;
        let records = if let Some(row) = correction {
            from_ref(row)
        } else {
            data = crate::ports::school_life::Attendance::records(self.repo, id)?;
            &data[..]
        };
        if correction.is_none() && records.iter().all(|v| v.entry.status == Mark::Present) {
            return Ok(());
        }
        let group = self.repo.class(&sheet.class_group_id)?;
        let (title, start, end) = if let Some(lesson) = sheet.lesson_session_id {
            let q = crate::ports::timetable::LessonScope {
                lessons: vec![lesson],
                classes: vec![],
                subjects: vec![],
            };
            let Some(l) = self
                .repo
                .sessions(&q, None)?
                .pop()
                .filter(|l| l.class_group_id == group.id && l.school_id == self.school.id)
            else {
                return Ok(());
            };
            (l.display_label, l.starts_at, l.ends_at)
        } else {
            (
                self.locale.choose("Appel du jour", "Daily attendance"),
                sheet.date,
                sheet.date + chrono::Duration::days(1),
            )
        };
        for row in records {
            let entry = &row.entry;
            if correction.is_none() && entry.status == Mark::Present {
                continue;
            }
            let (status, label) = self.locale.attendance(entry.status);
            let suffix = correction.map_or_else(String::new, |m| {
                format!(":{}", documents::iso(m.updated_at))
            });
            let key = format!("{KEY}:{}:{id}:{status}{suffix}", entry.student_id);
            let time = self.locale.local_time(start, self.school)?;
            self.family(
                &entry.student_id,
                Audience::Attendance,
                KEY,
                &key,
                Vars::from([
                    ("statusLabel", label),
                    ("status", status.into()),
                    ("sessionDate", self.locale.local_date(start, self.school)?),
                    ("sessionTitle", title.clone()),
                    (
                        "sessionTimeRange",
                        format!("{time}–{}", self.locale.local_time(end, self.school)?),
                    ),
                    ("sessionTime", time),
                    ("classGroupName", group.name.clone()),
                ]),
            )?;
        }
        Ok(())
    }
    pub(super) fn marks(&self, id: &str, changes: Option<&[assessments::Change]>) -> Result<()> {
        const KEY: &str = "assessment.result_recorded";
        let Some(sheet) = self
            .repo
            .assessment(id)?
            .filter(|s| s.marks_status == assessments::Stage::Submitted)
        else {
            return Ok(());
        };
        let group = self.repo.class(&sheet.class_group_id)?;
        let program = self.repo.program(Some(&group.academic_year_id))?;
        let name = program
            .offerings
            .iter()
            .find(|o| o.id == sheet.class_subject_id && o.class_group_id == group.id)
            .and_then(|o| program.subjects.iter().find(|s| s.id == o.subject_id))
            .map_or("", |s| &s.name);
        let period = self
            .repo
            .periods()?
            .into_iter()
            .find(|p| p.id == sheet.period_id)
            .map(|p| p.name)
            .unwrap_or_default();
        for row in self.repo.assessment_results(from_ref(&sheet.id))? {
            if changes.is_some_and(|set| !set.iter().any(|c| c.result_id == row.id)) {
                continue;
            }
            let display = row.score.map_or_else(
                || self.locale.choose("Enregistrée", "Recorded"),
                |s| format!("{s}/{}", sheet.max_score),
            );
            let key = format!("{KEY}:{}:{}", row.id, row.revision);
            self.family(
                &row.student_id,
                Audience::Academic,
                KEY,
                &key,
                Vars::from([
                    ("assessmentTitle", sheet.title.clone()),
                    ("subjectName", name.into()),
                    ("periodName", period.clone()),
                    (
                        "score",
                        row.score.map(|v| v.to_string()).unwrap_or_default(),
                    ),
                    ("maxScore", sheet.max_score.to_string()),
                    ("scoreDisplay", display),
                ]),
            )?;
        }
        Ok(())
    }
}
