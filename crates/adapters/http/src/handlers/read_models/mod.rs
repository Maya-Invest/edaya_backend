//! School reads run after session checks and specialized command and entity handlers.
pub(super) mod assignments;
mod catalog;
mod dashboard;
mod directory;
mod home;
mod profiles;
mod records;
mod shell;

use crate::{
    SchoolStore,
    handlers::{people::family, school_life::attendance},
};
use edaya_school::{
    domain::{Error, Instant, Result},
    ports::read_models::Collection,
    services::Session,
};
use serde_json::Value;

pub(crate) fn handle(
    repo: &impl SchoolStore,
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    use directory::Directory;
    let actor = &session.actor;
    match (method, path) {
        ("GET", "/core/directory/students") => {
            directory::list(repo, session, Directory::Students, input)
        }
        ("GET", "/core/directory/guardians") => {
            directory::list(repo, session, Directory::Guardians, input)
        }
        ("GET", "/core/directory/teachers") => {
            directory::list(repo, session, Directory::Teachers, input)
        }
        ("GET", "/core/directory/staff") => directory::list(repo, session, Directory::Staff, input),
        ("GET", "/core/directory/class-roster/member-ids") => {
            directory::members(repo, actor, input)
        }
        ("POST", "/core/queries/get-guardian-profile") => profiles::guardian(repo, actor, input),
        ("POST", "/core/queries/get-student-contacts") => profiles::contacts(repo, actor, input),
        ("POST", "/core/queries/get-student-profile") => profiles::student(repo, actor, input),
        ("POST", "/core/queries/get-school-overview") => {
            dashboard::overview(repo, actor, input, now)
        }
        ("POST", "/core/queries/get-academic-context") => {
            shell::academic_context(repo, actor, input)
        }
        ("POST", "/core/queries/get-app-shell-counts") => shell::counts(repo, actor, input),
        ("POST", "/core/queries/get-staff-shell-supplement") => {
            shell::supplement(repo, actor, input)
        }
        ("POST", "/core/queries/get-teacher-assignment-catalog") => {
            assignments::catalog(repo, session, input)
        }
        ("GET", "/core/guardian/child-choices") => home::choices(repo, actor),
        ("GET", "/core/guardian/home/highlights") => home::highlights(repo, actor, input, now),
        ("POST", "/core/queries/get-guardian-home") => home::guardian(repo, actor, input, now),
        _ => {
            let (resource, action) = path
                .strip_prefix("/core/entities/")
                .and_then(|p| p.split_once('/'))
                .filter(|(_, action)| !action.is_empty() && !action.contains('/'))
                .ok_or(Error::Missing)?;
            entity(repo, session, method, resource, action, input)
        }
    }
}

fn entity(
    repo: &impl SchoolStore,
    session: &Session,
    method: &str,
    resource: &str,
    action: &str,
    input: Value,
) -> Result<Value> {
    use edaya_school::services::read_models::records::{AttendanceView, attendance_view};
    let view = attendance_view(&session.actor);
    let collection = match resource {
        "account-invitations" => Collection::Invitations,
        "guardians" => Collection::Guardians,
        "guardian-links" => Collection::Links,
        "students" => Collection::Students,
        "enrollments" => Collection::Enrollments,
        // Only staff use generic attendance queries. Other profiles have scoped lists.
        "attendance-records" if matches!(view, AttendanceView::Staff) => Collection::Marks,
        "attendance-sheets" if matches!(view, AttendanceView::Staff) => Collection::Sheets,
        "attendance-records" if method == "POST" && action == "list" => {
            return if matches!(view, AttendanceView::Teacher) {
                attendance::teacher_records(repo, session, input)
            } else {
                family::records(repo, session, input)
            };
        }
        "attendance-sheets" if method == "POST" && action == "list" => {
            return family::sheets(repo, session, input);
        }
        _ => return catalog::read(repo, session, method, resource, action, input),
    };
    records::read(repo, session, collection, method, action, input)
}
