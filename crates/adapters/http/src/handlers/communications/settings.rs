use crate::{request::body, response::render, shared::entities};
use edaya_school::{
    domain::{
        Error, Instant, Result,
        access::authorization::Actor,
        communications::{DeliveryMethods, PreviewInput},
    },
    ports::communications::Communications,
    services::communications as app,
};
use serde_json::{Value, json};

pub(crate) enum Action {
    Contact,
    Configure,
    Read,
    Preview,
    PreviewContext,
}

pub(super) fn handle(
    repo: &impl Communications,
    actor: &Actor,
    action: Action,
    mut input: Value,
    now: Instant,
    methods: &DeliveryMethods,
) -> Result<Value> {
    if !matches!(action, Action::PreviewContext) {
        entities::dated(&mut input, &["createdAt", "expiresAt", "publishedAt"])?;
    }
    match action {
        Action::Contact => render(app::contact(repo, actor, body(input)?)?),
        Action::Configure => render(app::change(repo, actor, body(input)?, now, methods)?),
        Action::Read => {
            if input != json!({}) {
                return Err(Error::Invalid("Unexpected settings query"));
            }
            let mut settings = render(app::settings(repo, actor)?)?;
            settings
                .as_object_mut()
                .ok_or(Error::Storage)?
                .remove("createdAt");
            Ok(json!({"settings":settings}))
        }
        Action::Preview => render(app::preview(repo, actor, body(input)?)?),
        Action::PreviewContext => {
            app::settings(repo, actor)?;
            let input: PreviewInput = body(input)?;
            input.validate()?;
            let school = repo.school_info()?;
            Ok(json!({"input":input, "schoolName":school.name, "timeZone":school.time_zone}))
        }
    }
}
