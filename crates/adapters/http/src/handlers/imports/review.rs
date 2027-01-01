use super::*;

pub(super) fn confirm(repo: &impl Imports, s: &Session, q: Fields, at: Instant) -> Result<Value> {
    let id = q.batch(&["revision", "previewDigest"])?;
    let digest = q.string("previewDigest")?;
    let invalid = Error::Invalid("Invalid preview");
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    {
        return Err(invalid);
    }
    let revision = q.read("revision")?;
    if revision == 0 {
        return Err(invalid);
    }
    render(app::confirm(repo, s, id, revision, digest, at)?)
}

pub(super) fn candidates(repo: &impl Imports, a: &Actor, q: Fields) -> Result<Value> {
    let id = q.batch(&["rowId", "field"])?;
    app::candidates(repo, a, id, q.string("rowId")?, q.string("field")?)
}

pub(super) fn resolve(repo: &impl Imports, a: &Actor, q: Fields, at: Instant) -> Result<Value> {
    let many = q.0.get("rows").is_some();
    let id = q.batch(if many {
        &["revision", "rows"]
    } else {
        &["rowId", "field", "targetId", "revision", "decision"]
    })?;
    let choices = if many {
        let rows: Vec<Value> = q.read("rows")?;
        if rows.is_empty() || rows.len() > MAX_CHOICES {
            return Err(Error::Invalid("Invalid rows"));
        }
        rows.iter()
            .map(|row| {
                let q = Fields(row);
                q.check(&["rowId", "field", "targetId", "decision"])?;
                choice(&q)
            })
            .collect::<Result<_>>()?
    } else {
        vec![choice(&q)?]
    };
    render(app::resolve(repo, a, id, q.read("revision")?, choices, at)?)
}

/// Keeps the request below the 1 MB that the Worker reads. A larger import
/// sends its choices in several requests.
const MAX_CHOICES: usize = 5_000;

fn choice(q: &Fields) -> Result<app::Resolution> {
    let decision = q.optional("decision")?;
    if !matches!(decision, None | Some("create" | "update")) {
        return Err(Error::Invalid("Invalid decision"));
    }
    Ok(app::Resolution {
        row_id: q.string("rowId")?.into(),
        field: q.string("field")?.into(),
        target: q.optional("targetId")?.map(String::from),
        decision: decision.map(String::from),
    })
}
