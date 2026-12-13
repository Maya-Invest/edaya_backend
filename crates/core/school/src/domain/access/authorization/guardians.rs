use super::*;
use crate::domain::people::family;

impl Actor {
    pub fn manage_guardian(&self) -> Result<()> {
        if self.profile.kind == Kind::Staff
            && self.profile.grants.iter().any(|g| {
                g.permission == "PARENT_MANAGE"
                    && g.academic_year_id
                        .as_ref()
                        .is_none_or(|y| self.year() == Some(y))
                    && g.scopes.iter().any(|s| matches!(s, Scope::School))
            })
        {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }

    pub fn require_guardian(&self) -> Result<&ActorId> {
        if self.profile.kind == Kind::Guardian {
            Ok(&self.profile.actor_id)
        } else {
            Err(Error::Forbidden)
        }
    }

    pub fn require_child(&self, student: &StudentId) -> Result<()> {
        self.require_guardian()?;
        if self.profile.grants.iter().any(|g| {
            g.permission == "GUARDIAN_SELF_READ"
                && g.scopes
                    .iter()
                    .any(|s| matches!(s, Scope::Student{student_id} if student_id==student))
        }) {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }
}

/// Build relationship grants from the current links inside this request's transaction.
pub fn bind_guardian(
    profile: &mut Profile,
    guardian: &family::Guardian,
    linked: Vec<StudentId>,
) -> Result<()> {
    if profile.kind != Kind::Guardian
        || profile.actor_id != guardian.id
        || profile.school_id != guardian.school_id
        || guardian.subject_id.as_ref() != Some(&profile.subject_id)
        || !guardian.has_access
    {
        return Err(Error::Forbidden);
    }
    profile.grants.clear();
    profile.grants.push(Grant {
        permission: "WORKSPACE_ACCESS".into(),
        source: "relationship".into(),
        scopes: vec![Scope::School],
        academic_year_id: None,
        starts_at: None,
        ends_at: None,
    });
    if !linked.is_empty() {
        let scopes: Vec<_> = linked
            .into_iter()
            .map(|student_id| Scope::Student { student_id })
            .collect();
        for permission in [
            "GUARDIAN_SELF_READ",
            "ATTENDANCE_READ",
            "STUDENT_READ",
            "ENROLLMENT_READ",
            "CLASS_READ",
        ] {
            profile.grants.push(Grant {
                permission: permission.into(),
                source: "relationship".into(),
                scopes: scopes.clone(),
                academic_year_id: None,
                starts_at: None,
                ends_at: None,
            });
        }
    }
    Ok(())
}
