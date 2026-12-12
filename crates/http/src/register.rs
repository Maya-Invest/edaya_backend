use super::*;
use edaya_application::{
    Session,
    register::{self as app, Register},
};
use edaya_domain::register::Page;
pub(super) fn justify(
    repo: &impl Register,
    session: &Session,
    path: &str,
    input: Value,
    now: Instant,
) -> Result<Value> {
    if path.ends_with("review-attendance-justification") {
        render(app::review(repo, &session.actor, body(input)?, now)?)
    } else {
        render(app::ask(repo, &session.actor, body(input)?)?)
    }
}
pub(super) fn history(repo: &impl Register, session: &Session, input: Value) -> Result<Value> {
    let student = body::<StudentId>(input["studentId"].clone())?;
    let limit = input
        .get("limit")
        .map(|v| {
            v.as_str()
                .ok_or(Error::Invalid("Invalid limit"))?
                .parse::<usize>()
                .map_err(|_| Error::Invalid("Invalid limit"))
        })
        .transpose()?
        .unwrap_or(30);
    let invalid = Error::Invalid("Invalid student history cursor");
    let after = if let Some(cursor) = input.get("cursor") {
        let (tab, child, subject, order, id): (String, String, Option<String>, String, String) =
            serde_json::from_str(cursor.as_str().ok_or(invalid.clone())?)
                .map_err(|_| invalid.clone())?;
        if tab != "attendance" || child != student.as_str() || subject.is_some() || id.is_empty() {
            return Err(invalid);
        }
        Some((order, id))
    } else {
        None
    };
    let query = Page {
        student,
        limit,
        after,
    };
    let mut page = app::history(repo, &session.actor, &query)?;
    let next = if page.items.len() > limit {
        page.items.truncate(limit);
        let row = page.items.last().ok_or(Error::Storage)?;
        Some(
            json!([
                "attendance",
                query.student,
                null,
                format!("{}{}", row.date, row.time.as_deref().unwrap_or_default()),
                row.id
            ])
            .to_string(),
        )
    } else {
        None
    };
    Ok(
        json!({"items":page.items,"present":page.present,"absent":page.absent,"late":page.late,"nextCursor":next}),
    )
}
