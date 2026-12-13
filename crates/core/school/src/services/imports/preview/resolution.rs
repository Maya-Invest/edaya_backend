use super::*;

pub fn candidates(
    repo: &impl Imports,
    a: &Actor,
    id: &str,
    row: &str,
    field: &str,
) -> Result<Value> {
    let b = batch(repo, a, id, true)?;
    let rows = repo.import_rows(id)?;
    let r = rows
        .iter()
        .find(|r| r.id == row)
        .ok_or(violation("IMPORT_ROW_ID_UNKNOWN"))?;
    auth::write(a, r.kind)?;
    let parts = if field == "target" {
        json!([r.kind.name()])
    } else {
        serde_json::from_str(field).map_err(|_| violation("IMPORT_RESOLUTION_INVALID"))?
    };
    let k = text(&parts[0]);
    if k.is_empty() {
        return Err(violation("IMPORT_RESOLUTION_INVALID"));
    }
    auth::read(a, k)?;
    let mut facts = Facts::new(repo, &b);
    let mut list = vec![];
    if let Some(ids) = r
        .issues
        .iter()
        .find(|i| i.column.as_deref() == Some(field))
        .and_then(|i| i.candidates.as_ref())
    {
        for id in ids {
            let candidate = rows
                .iter()
                .find(|r| r.kind.name() == k && r.target_id == *id)
                .and_then(|r| r.proposed.clone())
                .or(facts.get(k, id)?)
                .ok_or(violation("IMPORT_TARGET_RESTRICTED_OR_MISSING"))?;
            list.push(pick(&candidate, &["id", "name", "shortName", "identifier"]));
        }
    }
    Ok(json!({"revision":b.revision,"candidates":list}))
}
pub struct Resolution {
    pub row_id: String,
    pub field: String,
    pub revision: u32,
    pub target: Option<String>,
    pub decision: Option<String>,
}
pub fn resolve(
    repo: &impl Imports,
    a: &Actor,
    id: &str,
    q: Resolution,
    at: Instant,
) -> Result<Detail> {
    let mut b = batch(repo, a, id, true)?;
    b.mutable()?;
    if b.revision != q.revision {
        return Err(violation("IMPORT_PREVIEW_STALE"));
    }
    let mut r = repo
        .import_rows(id)?
        .into_iter()
        .find(|r| r.id == q.row_id && !r.outcome.done())
        .ok_or(violation("IMPORT_ROW_ID_UNKNOWN"))?;
    auth::write(a, r.kind)?;
    let invalid = violation("IMPORT_RESOLUTION_INVALID");
    if q.field == "target" {
        if !r.kind.named() {
            return Err(invalid);
        }
        if !blank(&r.values["target_id"])
            || repo
                .import_identity(r.kind, &r.source_key)?
                .is_some_and(|i| i.bound)
        {
            return Err(violation("IMPORT_IDENTITY_CONFLICT"));
        }
        match (q.decision.as_deref(), q.target) {
            (Some("create"), _) => {
                if r.current.is_some() {
                    r.target_id = repo.import_id()
                }
            }
            (Some("update"), Some(target)) => {
                if Facts::new(repo, &b).get(r.kind.name(), &target)?.is_none() {
                    return Err(violation("IMPORT_TARGET_RESTRICTED_OR_MISSING"));
                }
                r.target_id = target;
            }
            _ => return Err(invalid),
        }
        r.target_decision = q.decision;
    } else {
        let target = q.target.ok_or_else(|| invalid.clone())?;
        if !r.issues.iter().any(|i| {
            i.column.as_deref() == Some(&q.field)
                && i.candidates
                    .as_ref()
                    .is_some_and(|ids| ids.contains(&target))
        }) {
            return Err(invalid);
        }
        r.reference_selections
            .get_or_insert_default()
            .insert(q.field, target);
    }
    repo.save_rows(&[r], at)?;
    b.invalidate(at);
    repo.save_batch(&b)?;
    validate(repo, a, id, false, at)
}
