use crate::{SchoolStore, request::body, shared::serialization::classes};
use edaya_school::{
    domain::{ClassId, Result, SchoolId, access::authorization::Actor},
    services::read_models::shell,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SchoolQuery {
    school_id: SchoolId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CountsQuery {
    school_id: SchoolId,
    #[serde(default)]
    class_group_ids: Vec<ClassId>,
}

pub(super) fn academic_context(
    repo: &impl SchoolStore,
    actor: &Actor,
    input: Value,
) -> Result<Value> {
    let q: SchoolQuery = body(input)?;
    let context = shell::academic(repo, actor, &q.school_id)?;
    Ok(json!({
        "school": context.school,
        "years": context.years,
        "periods": context.periods
    }))
}

fn render_counts(c: shell::Counts) -> Value {
    json!({
        "schoolId": c.school_id,
        "activeEnrollmentCountsByClass": c.active,
        "studentCount": c.population.students,
        "guardianCount": c.population.guardians,
        "teacherCount": c.population.teachers,
        "staffCount": c.population.staff
    })
}

pub(super) fn counts(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let q: CountsQuery = body(input)?;
    Ok(render_counts(shell::counts(
        repo,
        actor,
        &q.school_id,
        &q.class_group_ids,
    )?))
}

pub(super) fn supplement(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let q: SchoolQuery = body(input)?;
    let s = shell::supplement(repo, actor, &q.school_id)?;
    Ok(json!({
        "grades": s.grades,
        "definitions": s.definitions,
        "classes": classes(s.classes)?,
        "counts": render_counts(s.counts)
    }))
}
