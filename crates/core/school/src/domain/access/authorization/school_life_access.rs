use super::*;
use crate::domain::academics::teaching;

impl Actor {
    pub fn school_calendar(&self, event: &school_life::CalendarEntry) -> Result<()> {
        self.require_staff(&event.school_id)?;
        if self.year().is_some_and(|y| y != &event.academic_year_id)
            || !self.school_for_year("SCHOOL_CONFIGURE", &event.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
    pub fn note_access(&self, note: &school_life::Note, write: bool) -> bool {
        let p = self.profile();
        if p.kind != Kind::Staff || p.school_id != note.school_id {
            return false;
        }
        let grant = if write {
            "STUDENT_NOTE_MANAGE"
        } else {
            "STUDENT_NOTE_READ"
        };
        let administrator = p
            .grants
            .iter()
            .any(|g| g.source == "owner" && g.permission == grant);
        administrator
            || note.visibility != "admin_only" && (!write || note.author_staff_id == p.actor_id)
    }
    pub fn calendar_reader(&self) -> bool {
        let p = self.profile();
        match p.kind {
            Kind::Guardian => p
                .grants
                .iter()
                .any(|g| g.permission == "GUARDIAN_SELF_READ" && !g.scopes.is_empty()),
            Kind::Staff | Kind::Teacher => p
                .grants
                .iter()
                .any(|g| g.permission == "TIMETABLE_READ" && !g.scopes.is_empty()),
            Kind::Student => false,
        }
    }
}
impl Actor {
    pub fn feedback_access(&self, permission: &str) -> Result<()> {
        if self.profile.kind == Kind::Staff && self.school_grant(permission) {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn feedback_reader(&self) -> Result<()> {
        if [
            "FAMILY_FEEDBACK_CAMPAIGN_READ",
            "FAMILY_FEEDBACK_CAMPAIGN_MANAGE",
            "FAMILY_FEEDBACK_PUBLISH",
            "FAMILY_FEEDBACK_MODERATE",
        ]
        .iter()
        .any(|key| self.feedback_access(key).is_ok())
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn feedback_moderator(&self, teacher: &teaching::Teacher) -> Result<()> {
        if teacher.school_id != self.profile.school_id
            || teacher.subject_id.as_ref() == Some(&self.profile.subject_id)
        {
            return Err(Error::Forbidden);
        }
        self.feedback_access("FAMILY_FEEDBACK_MODERATE")
    }
}
