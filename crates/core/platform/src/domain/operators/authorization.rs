use super::Operator;
use crate::domain::{ActorId, Error, Principal, Result};

pub struct PlatformAccess(Operator);
impl PlatformAccess {
    pub fn bind(principal: &Principal, operator: Operator) -> Result<Self> {
        if !operator.is_active
            || principal.teacher_scope.is_some()
            || principal.subject != operator.subject_id
        {
            return Err(Error::Unauthorized);
        }
        Ok(Self(operator))
    }

    pub fn operator(&self) -> &Operator {
        &self.0
    }

    pub fn has(&self, action: &str) -> bool {
        self.0.permissions.iter().any(|a| a == action)
    }

    pub fn require(&self, actions: &[&str]) -> Result<()> {
        if actions.iter().any(|a| self.has(a)) {
            Ok(())
        } else {
            Err(Error::Forbidden)
        }
    }

    pub fn delegate(&self, target: &ActorId, permissions: &[String]) -> Result<()> {
        self.require(&["PLATFORM_USER_MANAGE"])?;
        if self.0.id == *target {
            return Err(Error::Conflict(
                "PLATFORM_USER_SELF_EDIT",
                "Another operator must change your permissions or active status".into(),
            ));
        }
        if permissions.iter().any(|action| !self.has(action)) {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
}
