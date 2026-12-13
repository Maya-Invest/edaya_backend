use super::*;
use crate::domain::access::{Resolved, grain};
fn covers(held: &Scope, target: &Scope, classes: &[Class]) -> bool {
    if *held == Scope::School || held == target {
        return true;
    }
    if let Scope::All { grain: g } = held
        && grain(target) == Some(g)
    {
        return true;
    }
    if matches!(target, Scope::All { .. }) {
        return false;
    }
    let level = match target {
        Scope::ClassGroup { class_group_id } => classes
            .iter()
            .find(|c| c.id == *class_group_id)
            .map(|c| &c.grade_level_id),
        Scope::Subject { grade_level_id, .. } | Scope::GradeLevel { grade_level_id } => {
            Some(grade_level_id)
        }
        _ => None,
    };
    match held {
        Scope::All { grain } => grain == "grade_level" && level.is_some(),
        Scope::GradeLevel { grade_level_id } => Some(grade_level_id) == level,
        Scope::Subject {
            grade_level_id,
            class_group_id,
            subject_id,
        } => {
            matches!(target,Scope::Subject{class_group_id:cid,subject_id:sid,..} if level==Some(grade_level_id)&&(subject_id.is_none()||subject_id==sid)&&(class_group_id.is_none()||class_group_id==cid))
        }
        _ => false,
    }
}
impl Actor {
    pub fn access_control(&self, write: bool) -> Result<()> {
        self.require_staff(&self.profile.school_id)?;
        if self.school_grant(if write {
            "ACCESS_CONTROL_MANAGE"
        } else {
            "ACCESS_CONTROL_READ"
        }) {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
    pub fn delegate_grant(
        &self,
        school: &School,
        grant: &Resolved,
        classes: &[Class],
        at: Instant,
    ) -> Result<()> {
        self.access_control(true)?;
        if school.id != grant.school_id || self.profile.school_id != school.id {
            return Err(Error::Forbidden);
        }
        if school.owner_subject_id.as_ref() == Some(&self.profile.subject_id) {
            return Ok(());
        }
        let start = grant.starts_at.unwrap_or(at);
        for target in &grant.scopes {
            if !self.profile.grants.iter().any(|g| {
                g.permission == grant.permission
                    && g.academic_year_id
                        .as_ref()
                        .is_none_or(|year| *year == grant.academic_year_id)
                    && g.starts_at.is_none_or(|v| v <= start)
                    && g.ends_at
                        .is_none_or(|v| grant.ends_at.is_some_and(|end| end <= v))
                    && g.scopes.iter().any(|s| covers(s, target, classes))
            }) {
                return Err(Error::Forbidden);
            }
        }
        Ok(())
    }
}
