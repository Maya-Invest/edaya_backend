use super::*;
use edaya_application::{Session, staff as service};

pub fn directory(
    repo: &impl service::StaffReads,
    session: &Session,
    input: Value,
) -> Result<Value> {
    let page = service::project(repo, session, body(input)?, None)?;
    let mut json = json!({"total":page.total,"staff":page.staff,"classGroups":catalog::classes(page.class_groups)?,
        "assignments":page.assignments,"classSubjects":page.program.offerings,"subjects":page.program.subjects});
    if let Some(id) = page.owner_subject_id {
        json["ownerSubjectId"] = json!(id)
    }
    Ok(json)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileQuery {
    school_id: SchoolId,
    staff_id: ActorId,
}
pub fn profile(repo: &impl service::StaffReads, session: &Session, input: Value) -> Result<Value> {
    let q: ProfileQuery = body(input)?;
    let mut page = service::profile(repo, session, &q.school_id, &q.staff_id)?;
    let Some(member) = page.staff.pop() else {
        return Ok(json!({"profile":null}));
    };
    let mut json = json!({"staff":member,"groups":catalog::classes(page.class_groups)?,
        "assignments":page.assignments,"classSubjects":page.program.offerings,"subjects":page.program.subjects});
    if let Some(id) = page.owner_subject_id {
        json["ownerSubjectId"] = json!(id)
    }
    Ok(json!({"profile":json}))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Status {
    staff_id: ActorId,
    is_active: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Remove {
    staff_id: ActorId,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Unassign {
    staff_assignment_id: String,
}
pub fn command(
    repo: &(impl service::StaffWrites + edaya_application::files::Files),
    session: &Session,
    path: &str,
    input: Value,
    issuer: &edaya_application::link::Issuer<'_>,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    match path {
        "/core/commands/register-staff-member" => render(people::register_staff(
            repo,
            actor,
            body(input)?,
            issuer,
            now,
        )?),
        "/core/commands/update-staff-member-profile" => {
            render(service::edit(repo, actor, body(input)?)?)
        }
        "/core/commands/update-staff-member-status" => {
            let q: Status = body(input)?;
            render(service::status(repo, actor, &q.staff_id, q.is_active)?)
        }
        "/core/commands/remove-staff-member" => {
            service::remove(repo, actor, &body::<Remove>(input)?.staff_id)?;
            Ok(json!({"message":"remove-staff-member completed"}))
        }
        "/core/commands/remove-staff-assignment" => {
            service::unassign(repo, actor, &body::<Unassign>(input)?.staff_assignment_id)?;
            Ok(json!({"message":"remove-staff-assignment completed"}))
        }
        _ => {
            let target = match path {
                "/core/commands/assign-staff" => None,
                "/core/commands/assign-staff-to-class" => Some("class_group"),
                "/core/commands/assign-staff-to-class-subject" => Some("class_subject"),
                "/core/commands/assign-staff-to-lesson-session" => Some("lesson_session"),
                _ => return Err(Error::Missing),
            };
            render(service::assign(repo, actor, body(input)?, target, now)?)
        }
    }
}
