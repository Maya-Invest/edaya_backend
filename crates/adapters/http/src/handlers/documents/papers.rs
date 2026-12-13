use super::sha;
use crate::request::body;
use edaya_school::{
    domain::{Error, Result, documents::Selection as Papers},
    ports::documents::Documents,
    services::{Session, documents as app},
};
use serde_json::{Value, json};

pub(super) fn page(repo: &impl Documents, s: &Session, input: Value) -> Result<Value> {
    let q: Papers = body(input)?;
    let fingerprint =
        sha(
            &serde_json::to_vec(&(s.actor.profile(), &q.student_id, &q.academic_year_id))
                .map_err(|_| Error::Storage)?,
        );
    let after = if let Some(token) = &q.cursor {
        let bad = Error::Invalid("Invalid family paper cursor");
        if token.len() > 4096 {
            return Err(bad);
        }
        let (key, id): (String, String) = serde_json::from_str(token).map_err(|_| bad.clone())?;
        if key != fingerprint || id.is_empty() {
            return Err(bad);
        }
        id
    } else {
        String::new()
    };
    let rows = app::papers(repo, s, &q, &after)?;
    let cursor = (rows.len() > app::PAPER_PAGE_SIZE)
        .then(|| json!([fingerprint, rows[app::PAPER_PAGE_SIZE - 1].id]).to_string());
    let items = rows
        .into_iter()
        .take(app::PAPER_PAGE_SIZE)
        .map(|r| {
            json!({
                "id": r.id,
                "templateKey": r.template_key,
                "sourceId": r.source_id,
                "number": r.number,
                "status": "ready"
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "studentId": q.student_id,
        "academicYearId": q.academic_year_id,
        "items": items,
        "nextCursor": cursor
    }))
}
