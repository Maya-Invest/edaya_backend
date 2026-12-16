use super::*;
use edaya_platform::domain::support::{Action, Manager, Permit, View};
pub(super) async fn school(env: &Env, mut req: SchoolRequest) -> Result<Response> {
    let (prefix, target) = if req
        .path
        .starts_with("/core/school-administration/ownership/")
    {
        (
            "/core/school-administration/ownership/",
            "internal-ownership",
        )
    } else if req
        .path
        .starts_with("/core/school-administration/preferences/")
    {
        (
            "/core/school-administration/preferences/",
            "internal-school-preferences",
        )
    } else {
        (
            "/core/school-administration/support/",
            "internal-school-support",
        )
    };
    let action = req.path.trim_start_matches(prefix).to_owned();
    let input = req.body.take();
    req.path = "internal-school-manager".into();
    let school = env
        .durable_object("SCHOOLS")?
        .get_by_name(&Key::School(req.school.as_str().to_owned()).name())?;
    let mut access = internal(school, serde_json::to_string(&req)?).await?;
    if access.status_code() != 200 {
        return Ok(access);
    }
    let manager: Manager = access.json().await?;
    if manager.school_id != req.school || manager.subject != req.principal.subject {
        return reply(Err(Error::Forbidden));
    }
    let platform = env
        .durable_object("PLATFORM")?
        .get_by_name(&Key::Platform.name())?;
    let request = PlatformRequest {
        method: "POST".into(),
        path: target.into(),
        principal: req.principal,
        body: serde_json::to_value((manager, action, input))?,
    };
    internal(platform, serde_json::to_string(&request)?).await
}

pub(super) async fn read(env: &Env, mut req: PlatformRequest) -> Result<Response> {
    let platform = env
        .durable_object("PLATFORM")?
        .get_by_name(&Key::Platform.name())?;
    let mut allowed = internal(platform, serde_json::to_string(&req)?).await?;
    if allowed.status_code() != 200 {
        return Ok(allowed);
    }
    let permit: Permit = allowed.json().await?;
    let data = if matches!(permit.action, Action::Summary) {
        View::Summary
    } else {
        let stub = env
            .durable_object("SCHOOLS")?
            .get_by_name(&Key::School(permit.school.as_str().to_owned()).name())?;
        let input = SchoolRequest {
            method: "GET".into(),
            path: "internal-support-view".into(),
            school: permit.school.clone(),
            policy: None,
            principal: req.principal.clone(),
            kind: None,
            actor: None,
            year: None,
            body: serde_json::to_value(permit)?,
        };
        let mut result = internal(stub, serde_json::to_string(&input)?).await?;
        if result.status_code() != 200 {
            return Ok(result);
        }
        result.json::<View>().await?
    };
    // Recheck the grant after the school call and commit its audit before releasing the view.
    let platform = env
        .durable_object("PLATFORM")?
        .get_by_name(&Key::Platform.name())?;
    req.path = "internal-finish-support".into();
    req.body = serde_json::to_value((req.body, data))?;
    internal(platform, serde_json::to_string(&req)?).await
}
