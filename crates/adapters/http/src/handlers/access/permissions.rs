use crate::SchoolStore;
use crate::shared::permissions::permissions;
use edaya_school::domain::Result;
use edaya_school::services::Session;
use edaya_school::services::read_models::shell;
use serde_json::{Value, json};

pub(crate) fn catalog(repo: &impl SchoolStore, session: &Session) -> Result<Value> {
    shell::authorize_catalog(repo, &session.actor)?;
    permissions()
}

pub(crate) fn grants(session: &Session) -> Result<Value> {
    let actor = &session.actor;
    let profile = actor.profile();
    Ok(json!({
        "kind":profile.kind,"actorId":profile.actor_id,"schoolId":profile.school_id,
        "assuranceLevel":session.assurance,"grants":profile.grants
    }))
}
