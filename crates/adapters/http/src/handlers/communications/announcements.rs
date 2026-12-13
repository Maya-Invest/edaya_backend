use crate::{
    request::body,
    response::render,
    shared::{entities, filtering, serialization},
};
use edaya_school::{
    domain::{Error, Instant, Result, access::authorization::Actor},
    ports::communications::Communications,
    services::communications as app,
};
use serde_json::{Value, json};

pub(crate) enum Action<'a> {
    Catalog(&'a str, &'a str),
    Targets(&'a str, &'a str),
    Create,
    Update,
    Remove,
    AddTarget,
    RemoveTarget,
    Publish,
    Archive,
}

fn identifier<'a>(input: &'a Value, key: &str) -> Result<&'a str> {
    input[key]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or(Error::Invalid("Missing announcement identifier"))
}

pub(super) fn handle(
    repo: &impl Communications,
    actor: &Actor,
    action: Action<'_>,
    mut input: Value,
    at: Instant,
) -> Result<Value> {
    use Action::*;
    if !matches!(action, Catalog(..) | Targets(..)) {
        entities::dated(&mut input, &["createdAt", "expiresAt", "publishedAt"])?;
    }
    match action {
        Catalog(method, key) => filtering::resource(
            serialization::rows(app::announcements(repo, actor, at)?)?,
            method,
            key,
            input,
            &[
                "id",
                "schoolId",
                "title",
                "content",
                "createdBy",
                "status",
                "priority",
                "createdAt",
                "publishedAt",
                "expiresAt",
            ],
        ),
        Targets(method, key) => filtering::resource(
            serialization::rows(app::targets(repo, actor, at)?)?,
            method,
            key,
            input,
            &[
                "id",
                "announcementId",
                "targetKind",
                "targetId",
                "createdAt",
            ],
        ),
        Create => {
            if input["status"] == "draft" {
                input
                    .as_object_mut()
                    .ok_or(Error::Invalid("Invalid announcement"))?
                    .remove("status");
            }
            let mut row = render(app::draft(repo, actor, body(input)?, at)?)?;
            row.as_object_mut().ok_or(Error::Storage)?.remove("status");
            Ok(row)
        }
        Update => render(app::edit(repo, actor, body(input)?)?),
        AddTarget => render(app::add(repo, actor, body(input)?, at)?),
        RemoveTarget => {
            app::remove_target(repo, actor, identifier(&input, "announcementTargetId")?)?;
            Ok(json!({"message":"remove-announcement-target completed"}))
        }
        Remove => {
            app::remove(repo, actor, identifier(&input, "announcementId")?)?;
            Ok(json!({"message":"remove-announcement completed"}))
        }
        Publish => render(app::publish(repo, actor, body(input)?, at)?),
        Archive => render(app::archive(
            repo,
            actor,
            identifier(&input, "announcementId")?,
        )?),
    }
}
