use super::*;
pub(super) fn year(repo: &impl Imports, y: &YearId) -> Result<()> {
    if !repo.has_year(y)? {
        return Err(violation("IMPORT_YEAR_INVALID"));
    }
    Ok(())
}
pub(super) fn date(v: Option<String>) -> Result<Option<String>> {
    v.filter(|s| !s.is_empty())
        .map(|s| import_date(&s))
        .transpose()
}
pub(super) fn batch(repo: &impl Imports, a: &Actor, id: &str, owner: bool) -> Result<Batch> {
    auth::session(a)?;
    let b = repo
        .import_batch(id)?
        .ok_or(violation("IMPORT_BATCH_NOT_FOUND"))?;
    if b.school_id != a.profile().school_id {
        return Err(Error::Forbidden);
    }
    if owner {
        auth::owner(a, &b)?
    }
    Ok(b)
}
