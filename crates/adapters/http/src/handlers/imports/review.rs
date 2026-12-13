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
    let id = q.batch(&["rowId", "field", "targetId", "revision", "decision"])?;
    let decision = q.optional("decision")?;
    if !matches!(decision, None | Some("create" | "update")) {
        return Err(Error::Invalid("Invalid decision"));
    }
    let resolution = app::Resolution {
        row_id: q.string("rowId")?.into(),
        field: q.string("field")?.into(),
        revision: q.read("revision")?,
        target: q.optional("targetId")?.map(String::from),
        decision: decision.map(String::from),
    };
    render(app::resolve(repo, a, id, resolution, at)?)
}
