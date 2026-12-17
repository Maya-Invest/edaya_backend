use edaya_school::{
    domain::{Error, Instant, Result, access::authorization::Actor, feedback::Filter},
    ports::feedback::Feedback,
    services::feedback as app,
};
use serde_json::json;

pub struct History {
    pub rows: Vec<app::Summary>,
    pub total: usize,
    pub next: Option<String>,
}
pub fn history(repo: &impl Feedback, a: &Actor, q: Filter, export: bool) -> Result<History> {
    let p = a.profile();
    let scope = crate::checksum(
        serde_json::to_vec(&(
            &p.school_id,
            p.kind,
            &p.subject_id,
            &p.actor_id,
            a.year(),
            &q.academic_year_id,
            q.lang.as_deref().unwrap_or("fr"),
            q.status,
            q.q.as_deref().unwrap_or(""),
        ))
        .map_err(|_| Error::Storage)?,
    );
    let mut rows = app::list(repo, a, &q)?;
    let search = q.q.unwrap_or_default().trim().to_lowercase();
    rows.retain(|v| {
        v.campaign.title.to_lowercase().contains(&search)
            || v.title.to_lowercase().contains(&search)
            || json!(v.campaign.status)
                .as_str()
                .is_some_and(|status| status.contains(&search))
    });
    let total = rows.len();
    let mut next = None;
    if !export {
        if let Some(cursor) = q.cursor {
            let invalid = || Error::Invalid("Invalid campaign history cursor");
            let (key, at, id): (String, Instant, String) =
                serde_json::from_str(&cursor).map_err(|_| invalid())?;
            if scope != key || id.is_empty() || cursor.len() > 4096 {
                return Err(invalid());
            }
            rows.retain(|r| (r.campaign.created_at, &r.campaign.id) < (at, &id))
        }
        if rows.len() > 30 {
            rows.truncate(30);
            let c = &rows.last().ok_or(Error::Storage)?.campaign;
            next = Some(
                json!([
                    scope,
                    c.created_at.format("%Y-%m-%dT%H:%M:%S%.6fZ").to_string(),
                    c.id
                ])
                .to_string(),
            )
        }
    }
    Ok(History { rows, total, next })
}
