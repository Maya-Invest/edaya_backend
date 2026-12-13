use crate::SchoolStore;
use crate::handlers::people::guardians::GuardianQuery;
use crate::request::body;
use edaya_school::domain::access::authorization::Actor;
use edaya_school::domain::{Result, StudentId};
use edaya_school::services::read_models::profiles;
use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) fn guardian(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let q: GuardianQuery = body(input)?;
    let (guardian, links) = profiles::guardian(repo, actor, &q.guardian_id)?;
    Ok(json!({"guardian":guardian,"links":links}))
}

pub(crate) fn contacts(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Contacts {
        student_id: StudentId,
    }
    let q: Contacts = body(input)?;
    let (links, guardians) = profiles::contacts(repo, actor, &q.student_id)?;
    Ok(json!({"links":links,"guardians":guardians}))
}

pub(crate) fn student(repo: &impl SchoolStore, actor: &Actor, input: Value) -> Result<Value> {
    let Some(p) = profiles::student(repo, actor, body(input)?)? else {
        return Ok(json!({"profile":null}));
    };
    let guardian = p
        .guardian
        .map(|g| json!({"firstName":g.first_name,"lastName":g.last_name}));
    let mut profile = json!({"student":p.student,"guardian":guardian,"average":p.average,"attendance":p.attendance,"classId":""});
    if let Some(e) = p.placement {
        profile["enrollmentId"] = json!(e.id);
        profile["classId"] = json!(e.class_group_id);
    }
    Ok(json!({"profile":profile}))
}
