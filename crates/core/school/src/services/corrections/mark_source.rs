use super::*;

pub struct MarkSource {
    pub(super) record: Record,
    pub(super) sheet: Sheet,
    pub(super) class: Class,
    pub(super) history: Vec<MarkEvent>,
}
impl MarkSource {
    pub(super) fn load(
        repo: &impl Corrections,
        actor: &Actor,
        id: &str,
        review: bool,
    ) -> Result<Self> {
        let record = repo.mark(id)?;
        let sheet = repo.sheet(&record.sheet_id)?.ok_or(Error::Forbidden)?;
        let class = repo.class(&sheet.class_group_id)?;
        if record.school_id != actor.profile().school_id
            || sheet.school_id != record.school_id
            || class.school_id != record.school_id
            || actor.year().is_some_and(|y| y != &class.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
        if review {
            if !can_review(actor, &class, "attendance") {
                return Err(Error::Forbidden);
            }
        } else {
            let lesson = sheet
                .lesson_session_id
                .as_ref()
                .map(|l| repo.lesson(l))
                .transpose()?;
            actor.call_attendance(&class, lesson.as_ref())?;
        }
        let history = repo.mark_history(id)?;
        Ok(Self {
            record,
            sheet,
            class,
            history,
        })
    }
    pub(super) fn payload(&self) -> MarkPayload {
        self.history
            .last()
            .map(|e| e.payload.clone())
            .unwrap_or_default()
    }
    pub(super) fn window(&self, repo: &impl Corrections) -> Result<(Instant, Instant)> {
        if let Some(id) = &self.sheet.lesson_session_id {
            let l = repo
                .sessions(
                    &LessonScope {
                        lessons: vec![id.clone()],
                        subjects: vec![],
                        classes: vec![],
                    },
                    None,
                )?
                .pop()
                .filter(|l| {
                    l.class_group_id == self.class.id && l.school_id == self.class.school_id
                })
                .ok_or(Error::Forbidden)?;
            Ok((l.starts_at, l.ends_at))
        } else {
            Ok((
                self.sheet.date,
                self.sheet
                    .date
                    .checked_add_signed(chrono::Duration::days(1))
                    .ok_or(Error::Storage)?,
            ))
        }
    }
    pub(super) fn apply(
        &mut self,
        repo: &impl Corrections,
        p: &Profile,
        action: &str,
        payload: MarkPayload,
        now: Instant,
    ) -> Result<u32> {
        let next = (self.history.len() as u32)
            .checked_add(1)
            .ok_or(Error::Storage)?;
        let event = MarkEvent {
            at: now,
            subject_id: p.subject_id.clone(),
            action: action.into(),
            payload,
        };
        repo.update_mark(&self.record, &event, next)?;
        Ok(next)
    }
}
