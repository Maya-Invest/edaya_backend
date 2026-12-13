use super::*;

fn counts<'a>(rows: impl Iterator<Item = (Outcome, Option<&'a Value>)>) -> Counts {
    let mut counts = Counts::new();
    let mut outcomes = std::collections::BTreeMap::new();
    for (outcome, result) in rows {
        *outcomes.entry(outcome).or_insert(0) += 1;
        if let Some(Value::Object(result)) = result {
            for (k, v) in result {
                if let Some(n) = v.as_u64() {
                    *counts.entry(k.clone()).or_default() += n as u32
                }
            }
        }
    }
    for (outcome, n) in outcomes {
        *counts.entry(text(&json!(outcome)).to_owned()).or_default() += n;
    }
    counts
}

// Detail, polling and history share precisely the same visibility rules.
// Resolve existing targets by kind and academic year, then check every
// reference in row order, even when two rows name the same target.
fn authorize_rows<'a>(
    repo: &impl Imports,
    a: &Actor,
    b: &Batch,
    rows: impl Iterator<Item = (ImportKind, &'a str, Option<&'a Links>)> + Clone,
) -> Result<()> {
    let mut requested = HashMap::<_, Vec<_>>::new();
    for (kind, id, _) in rows.clone() {
        requested.entry(kind).or_default().push(id);
    }
    let mut existing = HashMap::new();
    for (kind, ids) in requested {
        existing.insert(kind, repo.import_targets(kind, &b.academic_year_id, &ids)?);
    }
    for (kind, id, links) in rows {
        if !existing[&kind].contains(id) {
            if !auth::owns(a, b) {
                return Err(Error::Forbidden);
            }
            auth::write(a, kind)?;
        } else if let Some(links) = links {
            for key in links.keys() {
                let parts: Value = serde_json::from_str(key).map_err(|_| Error::Storage)?;
                auth::read(a, text(&parts[0]))?;
            }
        }
    }
    Ok(())
}

pub fn detail(repo: &impl Imports, a: &Actor, id: &str) -> Result<Detail> {
    let b = batch(repo, a, id, false)?;
    let files = repo.import_files(id)?;
    for f in &files {
        auth::read(a, f.kind.name())?
    }
    let rows = repo.import_rows(id)?;
    authorize_rows(
        repo,
        a,
        &b,
        rows.iter()
            .map(|r| (r.kind, r.target_id.as_str(), r.resolved_references.as_ref())),
    )?;
    Ok(Detail {
        batch: b,
        files,
        counts: counts(rows.iter().map(|r| (r.outcome, r.result.as_ref()))),
        rows,
    })
}

fn summaries(
    repo: &impl Imports,
    a: &Actor,
    b: &Batch,
) -> Result<Vec<crate::ports::imports::RowSummary>> {
    if b.school_id != a.profile().school_id {
        return Err(Error::Forbidden);
    }
    for kind in repo.import_file_kinds(&b.id)? {
        auth::read(a, kind.name())?;
    }
    let rows = repo.import_summaries(&b.id)?;
    authorize_rows(
        repo,
        a,
        b,
        rows.iter()
            .map(|r| (r.kind, r.target_id.as_str(), r.resolved_references.as_ref())),
    )?;
    Ok(rows)
}

pub fn status(repo: &impl Imports, a: &Actor, id: &str) -> Result<(Batch, Counts)> {
    let b = batch(repo, a, id, false)?;
    let rows = summaries(repo, a, &b)?;
    let counts = counts(rows.iter().map(|r| (r.outcome, r.result.as_ref())));
    Ok((b, counts))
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
        match summaries(repo, a, &b) {
            Ok(_) => batches.push(b),
            Err(Error::Forbidden) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(batches)
}
