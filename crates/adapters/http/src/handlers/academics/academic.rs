use crate::request::body;
use crate::response::render;
use crate::shared::entities;
use edaya_school::domain::academics::academic::{Resource, Save};
use edaya_school::domain::{Error, Instant, Result};
use edaya_school::{
    ports::academics::CalendarWrites,
    services::{Session, academics::academic as service},
};
use serde_json::{Value, json};

pub(crate) fn accepts(path: &str) -> bool {
    if let Some(cmd) = path.strip_prefix("/core/commands/") {
        return matches!(
            cmd,
            "create-academic-year"
                | "create-academic-period"
                | "archive-academic-year"
                | "publish-academic-year"
                | "publish-academic-period"
                | "configure-period-definition"
        );
    }
    matches!(
        path.strip_prefix("/core/entities/")
            .and_then(|v| v.split_once('/')),
        Some((
            "academic-years" | "academic-periods" | "period-definitions",
            "save" | "delete" | "batch-save" | "batch-delete"
        ))
    )
}

pub(crate) fn handle(
    repo: &impl CalendarWrites,
    session: &Session,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    let actor = &session.actor;
    let (kind, action) = match path.strip_prefix("/core/commands/") {
        Some("create-academic-year") => ("academic-years", "command"),
        Some("create-academic-period") => ("academic-periods", "command"),
        Some("configure-period-definition") => ("period-definitions", "command"),
        Some("archive-academic-year" | "publish-academic-year") => {
            return render(service::move_year(
                repo,
                actor,
                &body(input["academicYearId"].clone())?,
                path.ends_with("publish-academic-year"),
            )?);
        }
        Some("publish-academic-period") => {
            return render(service::publish_period(
                repo,
                actor,
                input["academicPeriodId"]
                    .as_str()
                    .ok_or(Error::Invalid("Missing academic period id"))?,
            )?);
        }
        _ => path
            .strip_prefix("/core/entities/")
            .and_then(|v| v.split_once('/'))
            .ok_or(Error::Missing)?,
    };
    let (resource, name) = match kind {
        "academic-years" => (Resource::Year, "academicYears"),
        "academic-periods" => (Resource::Period, "academicPeriods"),
        "period-definitions" => (Resource::Definition, "periodDefinitions"),
        _ => return Err(Error::Missing),
    };
    let command = action == "command";
    let save = |mut v: Value| -> Result<Value> {
        if !v.is_object() {
            return Err(Error::Invalid("Missing entity"));
        }
        if command && resource == Resource::Year {
            v["createdAt"] = json!(now);
            v["status"] = json!("draft");
        }
        if command && resource == Resource::Definition {
            v["schoolId"] = json!(actor.profile().school_id);
            if v.get("shortName").is_none()
                && let Some(old) = repo.definitions()?.into_iter().find(|d| v["id"] == d.id)
                && let Some(previous) = old.short_name
            {
                v["shortName"] = json!(previous)
            }
        }
        entities::named(&mut v, command, now)?;
        entities::dated(&mut v, &["startDate", "endDate", "createdAt"])?;
        let row = match resource {
            Resource::Year => {
                if v.get("status").is_none() {
                    v["status"] = json!("draft")
                }
                Save::Year(body(v)?)
            }
            Resource::Period => Save::Period(body(v)?),
            Resource::Definition => {
                if v.get("isTeachingSlot").is_none() {
                    v["isTeachingSlot"] = json!(true)
                }
                Save::Definition(body(v)?)
            }
        };
        service::save(repo, actor, &row)?;
        match row {
            Save::Year(v) => render(v),
            Save::Period(v) => render(v),
            Save::Definition(v) => render(v),
        }
    };
    if command {
        return save(input);
    }
    entities::mutation(name, action, input, save, |id| {
        service::remove(repo, actor, resource, id)
    })
}
