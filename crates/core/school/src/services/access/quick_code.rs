use crate::domain::access::authorization::Actor;
use crate::domain::{access::quick_code::*, *};
use crate::ports::access::Profiles;
use edaya_kernel::policy::Effective;

pub fn eligible(
    repo: &impl Profiles,
    policy: &Effective,
    scope: &TeacherScope,
    subject: &SubjectId,
) -> Result<bool> {
    if repo.school_info()?.id != scope.school_id {
        return Err(Error::Forbidden);
    }
    if !policy.active || !policy.teacher_codes || scope.school_id != policy.school_id {
        return Ok(false);
    }
    Ok(repo
        .teachers(Some(&scope.teacher_id))?
        .into_iter()
        .any(|t| {
            t.id == scope.teacher_id
                && t.school_id == scope.school_id
                && t.is_active
                && t.subject_id.as_ref() == Some(subject)
        }))
}
pub fn prepare(
    repo: &impl Profiles,
    actor: &Actor,
    policy: &Effective,
    id: ActorId,
    issue: Option<Issue>,
    now: Instant,
) -> Result<Request> {
    actor.require_staff(&policy.school_id)?;
    if !policy.active || !policy.teacher_codes || !actor.school_grant("ACCESS_CONTROL_MANAGE") {
        return Err(Error::Forbidden);
    }
    let teacher = repo
        .teachers(Some(&id))?
        .into_iter()
        .find(|t| t.school_id == policy.school_id && t.id == id)
        .ok_or(Error::Missing)?;
    let account_id = teacher
        .subject_id
        .filter(|_| teacher.is_active)
        .ok_or_else(|| {
            Error::Conflict(
                "TEACHER_NOT_LINKED",
                "An active linked teacher is required".into(),
            )
        })?;
    let school = repo.school_info()?;
    if school.id != policy.school_id {
        return Err(Error::Forbidden);
    }
    let windows = expiries(
        now,
        &school.time_zone,
        &repo.school_years()?,
        &repo.periods()?,
    )?;
    if let Some(q) = &issue
        && !windows.contains_key(&q.expiry)
    {
        return Err(Error::Conflict(
            "QUICK_CODE_UNAVAILABLE",
            "Delivery or expiry unavailable".into(),
        ));
    }
    Ok(Request {
        target: Target {
            teacher_id: id,
            school_id: school.id,
            account_id,
        },
        issue,
        expiries: windows,
    })
}
