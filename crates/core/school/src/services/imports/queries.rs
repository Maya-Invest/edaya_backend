use super::*;

fn counts(rows: &[Row]) -> Counts {
    let mut counts = Counts::new();
    for r in rows {
        *counts
            .entry(text(&json!(r.outcome)).to_owned())
            .or_default() += 1;
        if let Some(Value::Object(result)) = &r.result {
            for (k, v) in result {
                if let Some(n) = v.as_u64() {
                    *counts.entry(k.clone()).or_default() += n as u32
                }
            }
        }
    }
    counts
}
pub fn detail(repo: &impl Imports, a: &Actor, id: &str) -> Result<Detail> {
    let b = batch(repo, a, id, false)?;
    let files = repo.import_files(id)?;
    for f in &files {
        auth::read(a, f.kind.name())?
    }
    let rows = repo.import_rows(id)?;
    let mut facts = Facts::new(repo, &b);
    for row in &rows {
        if facts.get(row.kind.name(), &row.target_id)?.is_none() {
            if !auth::owns(a, &b) {
                return Err(Error::Forbidden);
            }
            auth::write(a, row.kind)?;
        } else {
            for links in row.resolved_references.iter() {
                for key in links.keys() {
                    let parts: Value = serde_json::from_str(key).map_err(|_| Error::Storage)?;
                    auth::read(a, text(&parts[0]))?;
                }
            }
        }
    }
    Ok(Detail {
        batch: b,
        files,
        counts: counts(&rows),
        rows,
    })
}
pub fn history(
    repo: &impl Imports,
    a: &Actor,
    before: Option<&str>,
    limit: u32,
) -> Result<Vec<Batch>> {
    auth::session(a)?;
    let mut batches = vec![];
    for b in repo.import_history(before, limit)? {
        match detail(repo, a, &b.id) {
            Ok(_) => batches.push(b),
            Err(Error::Forbidden) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(batches)
}
