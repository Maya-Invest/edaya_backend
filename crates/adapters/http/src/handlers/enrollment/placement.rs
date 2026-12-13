use crate::SchoolStore;
use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{Instant, Result, StudentId};
use edaya_school::services::enrollment::placement;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn enroll(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let mut input = input;
    entities::dated(&mut input, &["enrolledAt", "createdAt"])?;
    let row = placement::enroll(repo, actor, body(input)?, now)?;
    edaya_school::services::finance::student_changed(
        repo,
        actor,
        &row.student_id,
        &row.academic_year_id,
        "enrollment_changed",
        now,
    )?;
    render(row)
}

pub(crate) fn close(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let row = placement::close(repo, actor, body(input)?, now)?;
    edaya_school::services::finance::student_changed(
        repo,
        actor,
        &row.student_id,
        &row.academic_year_id,
        "enrollment_changed",
        now,
    )?;
    render(row)
}

pub(crate) fn decide(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    render(placement::decide(repo, actor, body(input)?, now)?)
}

pub(crate) fn transfer(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let row = placement::transfer(repo, actor, body(input)?, now)?;
    edaya_school::services::finance::student_changed(
        repo,
        actor,
        &row.student_id,
        &row.academic_year_id,
        "enrollment_changed",
        now,
    )?;
    render(row)
}

pub(crate) fn graduate(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let row = placement::graduate(repo, actor, body(input)?, now)?;
    edaya_school::services::finance::student_changed(
        repo,
        actor,
        &row.student_id,
        &row.academic_year_id,
        "enrollment_changed",
        now,
    )?;
    render(row)
}

pub(crate) fn history(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct History {
        student_id: StudentId,
    }
    let input: History = body(input)?;
    let (enrollments, classes) = placement::history(repo, actor, &input.student_id)?;
    Ok(
        json!({"enrollments":enrollments,"classes":classes.into_iter().map(|c|json!({"id":c.id,"name":c.name})).collect::<Vec<_>>()}),
    )
}

pub(crate) fn promote(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let row = placement::promote(repo, actor, body(input)?, now)?;
    edaya_school::services::finance::student_changed(
        repo,
        actor,
        &row.student_id,
        &row.academic_year_id,
        "enrollment_changed",
        now,
    )?;
    render(row)
}
