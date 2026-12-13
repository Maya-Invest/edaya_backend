pub(crate) mod permissions;
pub mod quick_code;

use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use crate::shared::filtering;
use crate::shared::permissions::permissions;
use crate::shared::serialization;
use edaya_school::domain::access::{Detach, Report, Revoke, Rules};
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::{
    ports::access::Access,
    services::{
        Session,
        access::{self as service, Manager},
    },
};
use serde::Serialize;
use serde_json::{Value, json};

pub(crate) fn accepts(method: &str, path: &str) -> bool {
    if let Some((kind, _)) = path
        .strip_prefix("/core/entities/")
        .and_then(|v| v.split_once('/'))
    {
        return matches!(method, "GET" | "POST")
            && matches!(
                kind,
                "staff-permission-assignments"
                    | "staff-permission-profiles"
                    | "staff-permission-profile-bindings"
                    | "staff-manual-permission-assignments"
                    | "staff-permission-scope-defaults"
            );
    }
    method == "POST"
        && matches!(
            path,
            "/core/authorization/scope/render"
                | "/core/authorization/scope-selections/render"
                | "/core/commands/configure-staff-permission-scope-defaults"
                | "/core/commands/remove-staff-permission"
                | "/core/commands/assign-staff-permission"
                | "/core/commands/configure-permission-profile"
                | "/core/commands/apply-staff-permission-profile"
                | "/core/commands/reorder-staff-permission-profiles"
                | "/core/commands/remove-staff-permission-profile"
        )
}

fn rules() -> Result<Rules> {
    body(permissions()?)
}

fn output((row, report): (impl Serialize, Report)) -> Result<Value> {
    let mut v = render(row)?;
    v["resolution"] = render(report)?;
    Ok(v)
}

pub(crate) fn handle(
    repo: &impl Access,
    s: &Session,
    method: &str,
    path: &str,
    mut q: Value,
    at: Instant,
) -> Result<Value> {
    let a = &s.actor;
    if let Some((name, key)) = path
        .strip_prefix("/core/entities/")
        .and_then(|v| v.split_once('/'))
    {
        if name == "staff-permission-profiles"
            && method == "POST"
            && matches!(key, "delete" | "batch-delete")
        {
            let mut manager = Manager::new(repo, a, rules()?, at)?;
            return entities::mutation(
                "staffPermissionProfiles",
                key,
                q,
                |_| Err(Error::Missing),
                |id| manager.delete(id),
            );
        }
        let mut fields = vec!["id", "schoolId", "createdAt", "updatedAt"];
        if name != "staff-permission-profiles" {
            fields.extend(["staffId", "academicYearId"])
        }
        let rows = match name {
            "staff-permission-profiles" => {
                fields.extend(["sourceKey", "name", "shortName", "description"]);
                serialization::rows(service::profiles(repo, a)?)?
            }
            "staff-permission-assignments" => {
                fields.extend([
                    "permission",
                    "status",
                    "startsAt",
                    "endsAt",
                    "sourceManualAssignmentId",
                    "sourceProfileBindingId",
                    "sourceProfileId",
                ]);
                serialization::rows(service::assignments(repo, a)?)?
            }
            "staff-permission-profile-bindings" => {
                fields.extend(["profileId", "sortOrder", "useDefaultScopes"]);
                serialization::rows(service::bindings(repo, a)?)?
            }
            "staff-manual-permission-assignments" => {
                fields.extend([
                    "permission",
                    "status",
                    "startsAt",
                    "endsAt",
                    "useDefaultScopes",
                ]);
                serialization::rows(service::manual(repo, a)?)?
            }
            "staff-permission-scope-defaults" => serialization::rows(service::defaults(repo, a)?)?,
            _ => return Err(Error::Missing),
        };
        return filtering::resource(rows, method, key, q, &fields);
    }
    if !matches!(
        path,
        "/core/commands/configure-permission-profile" | "/core/commands/assign-staff-permission"
    ) {
        entities::check_school(&mut q, &a.profile().school_id)?;
    }
    match path {
        "/core/authorization/scope/render" => {
            return Ok(json!({"items":service::render_grants(repo,a,&rules()?,body(q)?)?}));
        }
        "/core/authorization/scope-selections/render" => {
            return Ok(json!({"scopes":service::labels(repo,a,body(q)?)?}));
        }
        _ => {}
    }
    let mut manager = Manager::new(repo, a, rules()?, at)?;
    match path.strip_prefix("/core/commands/").ok_or(Error::Missing)? {
        "configure-permission-profile" => output(manager.configure(body(q)?)?),
        "configure-staff-permission-scope-defaults" => output(manager.defaults(body(q)?)?),
        "assign-staff-permission" => {
            entities::dated(&mut q, &["startsAt", "endsAt"])?;
            output(manager.assign(body(q)?)?)
        }
        "apply-staff-permission-profile" => output(manager.apply(body(q)?)?),
        "reorder-staff-permission-profiles" => {
            let (bindings, resolution) = manager.reorder(body(q)?)?;
            Ok(json!({"bindings":bindings,"resolution":resolution}))
        }
        "remove-staff-permission-profile" => {
            let c: Detach = body(q)?;
            Ok(
                json!({"staffId":c.staff_id,"profileId":c.profile_id,"resolution":manager.detach(&c)?}),
            )
        }
        "remove-staff-permission" => {
            let c: Revoke = body(q)?;
            Ok(json!({"assignmentId":c.assignment_id,"resolution":manager.revoke(&c)?}))
        }
        _ => Err(Error::Missing),
    }
}
