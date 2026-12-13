use super::*;
use serde_json::json;

pub(super) fn history(repo: &impl Imports, a: &Actor, q: Fields) -> Result<Value> {
    q.check(&["before", "limit"])?;
    let limit = q.limit(25, 100)?;
    Ok(json!({"batches":app::history(repo,a,q.optional("before")?,limit)?}))
}

pub(super) fn create(repo: &impl Imports, a: &Actor, q: Fields, at: Instant) -> Result<Value> {
    q.check(&[
        "academicYearId",
        "defaultOnExisting",
        "enrollmentEffectiveDate",
    ])?;
    let mode = q.provided("defaultOnExisting")?.unwrap_or_default();
    render(app::create(
        repo,
        a,
        q.read("academicYearId")?,
        mode,
        q.read("enrollmentEffectiveDate")?,
        at,
    )?)
}

pub(super) fn settings(repo: &impl Imports, a: &Actor, q: Fields, at: Instant) -> Result<Value> {
    let id = q.batch(&["defaultOnExisting", "enrollmentEffectiveDate"])?;
    render(app::settings(
        repo,
        a,
        id,
        q.read("defaultOnExisting")?,
        q.provided("enrollmentEffectiveDate")?,
        at,
    )?)
}

pub(super) fn status(repo: &impl Imports, a: &Actor, id: &str) -> Result<Value> {
    let (batch, counts) = app::status(repo, a, id)?;
    let (version, updated) = repo.import_progress(id)?;
    Ok(json!({"batch":batch,"counts":counts,"version":version,"updatedAt":updated}))
}
