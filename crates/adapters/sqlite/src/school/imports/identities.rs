use super::CHUNK;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{
    Result,
    imports::{Identity, ImportKind, Row, violation},
};
use std::collections::HashMap;

pub(super) fn lookup(
    repo: &Store<impl Sql>,
    kind: ImportKind,
    keys: &[&str],
) -> Result<HashMap<String, Identity>> {
    let mut identities = HashMap::new();
    for group in keys.chunks(CHUNK) {
        identities.extend(repo.query::<(String,Identity)>(
            "SELECT json_array(source,json_object('targetId',target,'bound',json(iif(bound=1,'true','false')))) AS doc
             FROM import_sources WHERE kind=?1 AND source IN (SELECT value FROM json_each(?2))",
            &[kind.name(),&encode(&group)?],
        )?);
    }
    Ok(identities)
}

pub(super) fn reserve(repo: &Store<impl Sql>, rows: &[&Row]) -> Result<()> {
    for group in rows.chunks(CHUNK) {
        let values: Vec<_> = group
            .iter()
            .map(|r| (r.kind.name(), &r.source_key, &r.target_id))
            .collect();
        let input = encode(&values)?;
        // Preview is allowed to redirect tentative identities only. Detect
        // conflicts inside the same transaction before changing any bindings.
        if !repo
            .0
            .documents(
                "SELECT s.source AS doc FROM json_each(?1) j CROSS JOIN import_sources s
             WHERE s.kind=j.value->>0 AND s.source=j.value->>1
               AND s.bound=1 AND s.target<>j.value->>2 LIMIT 1",
                &[&input],
            )?
            .is_empty()
        {
            return Err(violation("IMPORT_IDENTITY_CONFLICT"));
        }
        repo.0.execute(
            "INSERT INTO import_sources(kind,source,target,bound)
             SELECT value->>0,value->>1,value->>2,0 FROM json_each(?1) WHERE true
             ON CONFLICT(kind,source) DO UPDATE SET target=excluded.target
             WHERE bound=0 AND target<>excluded.target",
            &[&input],
        )?;
    }
    Ok(())
}

pub(super) fn outcomes(
    repo: &Store<impl Sql>,
    keys: &[(&str, &str)],
) -> Result<HashMap<String, Row>> {
    let mut done = HashMap::new();
    for group in keys.chunks(CHUNK) {
        let matches = repo.query::<Row>(
            "SELECT o.doc FROM json_each(?1) j CROSS JOIN import_outcomes o
             WHERE o.row_id=j.value->>0 AND o.digest=j.value->>1",
            &[&encode(&group)?],
        )?;
        done.extend(matches.into_iter().map(|r| (r.id.clone(), r)));
    }
    Ok(done)
}
