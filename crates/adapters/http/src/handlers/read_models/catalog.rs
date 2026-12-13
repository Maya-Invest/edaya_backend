mod fields;

use super::assignments::render_assignments;
use crate::response::render;
use crate::shared::{
    filtering::{self, BAD},
    serialization::{classes, rows},
};
use edaya_school::domain::{ActorId, Error, Kind, Result};
use edaya_school::services::academics::teaching;
use edaya_school::services::people::staff;
use edaya_school::services::read_models::shell;
use edaya_school::services::{Session, people::family};
use percent_encoding::percent_decode_str;
use serde_json::Value;

pub(super) fn read(
    repo: &(
         impl edaya_school::ports::timetable::Calendar + edaya_school::ports::notifications::Deliveries
     ),
    session: &Session,
    method: &str,
    resource: &str,
    action: &str,
    input: Value,
) -> Result<Value> {
    let (rows, fields): (Vec<Value>, &[&str]) = match resource {
        "message-deliveries" => (
            rows(edaya_school::services::notifications::delivery::messages(
                repo,
                &session.actor,
            )?)?,
            fields::MESSAGE_DELIVERIES,
        ),
        "lesson-sessions" => (
            rows(edaya_school::services::timetable::calendar::lessons(
                repo, session,
            )?)?,
            fields::LESSON_SESSIONS,
        ),
        "teachers" => (rows(teaching::teachers(repo, session)?)?, fields::TEACHERS),
        "teacher-assignments" => (
            render_assignments(repo, teaching::assignments(repo, session)?)?,
            fields::TEACHER_ASSIGNMENTS,
        ),
        "class-subjects" => (
            rows(teaching::catalog_program(repo, session)?.offerings)?,
            fields::CLASS_SUBJECTS,
        ),
        "subjects" => (
            rows(teaching::catalog_program(repo, session)?.subjects)?,
            fields::SUBJECTS,
        ),
        "staff-members" if method == "GET" => {
            let id = percent_decode_str(action).decode_utf8().map_err(|_| BAD)?;
            return render(shell::member(repo, &session.actor, &ActorId::new(&id)?)?);
        }
        "staff-members" => (
            rows(staff::members(repo, &session.actor)?)?,
            fields::STAFF_MEMBERS,
        ),
        "staff-assignments" => (
            rows(staff::assignments(repo, &session.actor)?)?,
            fields::STAFF_ASSIGNMENTS,
        ),
        "academic-periods" => (
            rows(shell::periods(repo, &session.actor)?)?,
            fields::ACADEMIC_PERIODS,
        ),
        "period-definitions" => (
            rows(shell::definitions(repo, &session.actor)?)?,
            fields::PERIOD_DEFINITIONS,
        ),
        "grade-levels" => (
            rows(shell::grades(repo, &session.actor)?)?,
            fields::GRADE_LEVELS,
        ),
        "class-groups" if method == "GET" && session.actor.profile().kind == Kind::Guardian => (
            classes(family::enrolled_classes(repo, &session.actor)?)?,
            &[],
        ),
        "class-groups" => (
            classes(shell::classes(repo, &session.actor)?)?,
            fields::CLASS_GROUPS,
        ),
        "schools" => (
            vec![render(family::school(repo, &session.actor)?)?],
            fields::SCHOOLS,
        ),
        "academic-years" => (
            family::years(repo, &session.actor)?
                .into_iter()
                .map(render)
                .collect::<Result<_>>()?,
            fields::ACADEMIC_YEARS,
        ),
        _ => return Err(Error::Missing),
    };
    filtering::resource(rows, method, action, input, fields)
}
