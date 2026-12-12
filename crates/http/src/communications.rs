use super::*;
use edaya_application::{
    Session,
    communications::{self as app, Communications},
};
pub(super) fn accepts(method: &str, path: &str) -> bool {
    matches!(method, "GET" | "POST")
        && (path.starts_with("/core/entities/announcements/")
            || path.starts_with("/core/entities/announcement-targets/"))
        || method == "POST"
            && matches!(
                path,
                "/core/commands/create-announcement"
                    | "/core/commands/update-announcement"
                    | "/core/commands/remove-announcement"
                    | "/core/commands/remove-announcement-target"
                    | "/core/commands/add-target"
                    | "/core/commands/publish-announcement"
                    | "/core/commands/archive-announcement"
                    | "/core/commands/update-notification-contact"
                    | "/core/commands/update-school-notification-configuration"
                    | "/core/queries/get-school-notification-configuration"
                    | "/core/queries/get-notification-template-preview"
            )
}
fn identifier<'a>(input: &'a Value, key: &str) -> Result<&'a str> {
    input[key]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or(Error::Invalid("Missing announcement identifier"))
}
pub(super) fn handle(
    repo: &impl Communications,
    s: &Session,
    method: &str,
    path: &str,
    mut q: Value,
    at: Instant,
    methods: &edaya_domain::communications::DeliveryMethods,
) -> Result<Value> {
    let a = &s.actor;
    if let Some(key) = path.strip_prefix("/core/entities/announcements/") {
        return catalog::resource(
            catalog::rows(app::announcements(repo, a, at)?)?,
            method,
            key,
            q,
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
        );
    }
    if let Some(key) = path.strip_prefix("/core/entities/announcement-targets/") {
        return catalog::resource(
            catalog::rows(app::targets(repo, a, at)?)?,
            method,
            key,
            q,
            &[
                "id",
                "announcementId",
                "targetKind",
                "targetId",
                "createdAt",
            ],
        );
    }
    entities::dated(&mut q, &["createdAt", "expiresAt", "publishedAt"])?;
    match path.rsplit('/').next().ok_or(Error::Missing)? {
        "create-announcement" => {
            if q["status"] == "draft" {
                q.as_object_mut()
                    .ok_or(Error::Invalid("Invalid announcement"))?
                    .remove("status");
            }
            let mut row = render(app::draft(repo, a, body(q)?, at)?)?;
            row.as_object_mut().ok_or(Error::Storage)?.remove("status");
            Ok(row)
        }
        "update-announcement" => render(app::edit(repo, a, body(q)?)?),
        "add-target" => render(app::add(repo, a, body(q)?, at)?),
        "remove-announcement-target" => {
            app::remove_target(repo, a, identifier(&q, "announcementTargetId")?)?;
            Ok(json!({"message":"remove-announcement-target completed"}))
        }
        "remove-announcement" => {
            app::remove(repo, a, identifier(&q, "announcementId")?)?;
            Ok(json!({"message":"remove-announcement completed"}))
        }
        "publish-announcement" => render(app::publish(repo, a, body(q)?, at)?),
        "archive-announcement" => render(app::archive(repo, a, identifier(&q, "announcementId")?)?),
        "update-notification-contact" => render(app::contact(repo, a, body(q)?)?),
        "update-school-notification-configuration" => {
            render(app::change(repo, a, body(q)?, at, methods)?)
        }
        "get-school-notification-configuration" => {
            if q != json!({}) {
                return Err(Error::Invalid("Unexpected settings query"));
            }
            let mut v = render(app::settings(repo, a)?)?;
            v.as_object_mut().ok_or(Error::Storage)?.remove("createdAt");
            Ok(json!({"settings":v}))
        }
        "get-notification-template-preview" => render(app::preview(repo, a, body(q)?)?),
        _ => Err(Error::Missing),
    }
}
