use super::remote::{Failure, Remote, checked, respond};
use super::*;
use edaya_application::access as flow;
use edaya_platform::domain::support::{Permit, View};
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
    respond(
        flow::manage(
            &req.school,
            &req.principal,
            async || {
                let res = internal(school, serde_json::to_string(&req)?).await?;
                Ok::<_, Failure>(checked(res)?.json().await?)
            },
            async |manager| {
                let platform = env
                    .durable_object("PLATFORM")?
                    .get_by_name(&Key::Platform.name())?;
                let request = PlatformRequest {
                    method: "POST".into(),
                    path: target.into(),
                    principal: req.principal.clone(),
                    body: serde_json::to_value((manager, action, input))?,
                };
                Ok(internal(platform, serde_json::to_string(&request)?).await?)
            },
        )
        .await,
    )
}

struct Inspection<'a> {
    env: &'a Env,
    req: PlatformRequest,
}
impl Inspection<'_> {
    async fn platform(&self) -> Remote<Response> {
        let platform = self
            .env
            .durable_object("PLATFORM")?
            .get_by_name(&Key::Platform.name())?;
        checked(internal(platform, serde_json::to_string(&self.req)?).await?)
    }
}
impl flow::Support for Inspection<'_> {
    type Error = Failure;
    type Output = Response;
    async fn permit(&self) -> Remote<Permit> {
        Ok(self.platform().await?.json().await?)
    }
    async fn read(&self, permit: Permit) -> Remote<View> {
        let env = self.env;
        let req = &self.req;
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

        Ok(
            checked(internal(stub, serde_json::to_string(&input)?).await?)?
                .json()
                .await?,
        )
    }
    async fn finish(mut self, view: View) -> Remote<Response> {
        self.req.path = "internal-finish-support".into();
        self.req.body = serde_json::to_value((self.req.body, view))?;
        self.platform().await
    }
}
pub(super) async fn read(env: &Env, req: PlatformRequest) -> Result<Response> {
    respond(flow::inspect(Inspection { env, req }).await)
}
