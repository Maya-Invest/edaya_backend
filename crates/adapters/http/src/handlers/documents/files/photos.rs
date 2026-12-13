use crate::{request::body, response::render};
use edaya_school::{
    domain::{Instant, Result, documents::files::Child},
    ports::documents::Files,
    services::{Session, documents::files as app},
};
use serde_json::{Value, json};

pub(crate) enum Action {
    Submit,
    Withdraw,
    Review,
    Publish,
    ChildPhoto,
}

impl Action {
    pub(in crate::handlers::documents) fn handle(
        self,
        repo: &impl Files,
        s: &Session,
        input: Value,
        max: u32,
        now: Instant,
    ) -> Result<Value> {
        match self {
            Self::Submit => render(app::submit(repo, s, body(input)?, max, now)?),
            Self::Withdraw | Self::Review => render(app::decide(
                repo,
                s,
                body(input)?,
                matches!(self, Self::Review),
                max,
                now,
            )?),
            Self::Publish => render(app::publish(repo, s, body(input)?, max, now)?),
            Self::ChildPhoto => child(repo, s, body(input)?),
        }
    }
}

fn child(repo: &impl Files, s: &Session, q: Child) -> Result<Value> {
    let (v, state) = app::child(repo, s, &q)?;
    let decision = match state {
        app::State::None => json!({"status":"none"}),
        app::State::Pending(row) => json!({
            "status": "pending",
            "ownSubmission": row.map(|r| json!({
                "id":r.id, "attachmentId":r.attachment_id, "version":r.version
            }))
        }),
        app::State::Rejected(reason) => json!({"status":"rejected","reason":reason}),
    };
    Ok(json!({
        "student": {
            "id": v.id, "schoolId": v.school_id, "firstName": v.first_name,
            "lastName": v.last_name, "status": v.status, "identifier": v.identifier, "photoUrl": v.photo_url
        },
        "academicYearId": q.academic_year_id,
        "decision": decision
    }))
}
