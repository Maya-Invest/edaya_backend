use super::CHUNK;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{Error, Instant, Result, imports::Row};

const MAX_BYTES: usize = 256 * 1024;

pub(super) fn save(repo: &Store<impl Sql>, rows: &[Row], at: Instant) -> Result<()> {
    let Some(first) = rows.first() else {
        return Ok(());
    };
    if rows.iter().any(|r| r.batch_id != first.batch_id) {
        return Err(Error::Storage);
    }
    // A single job normally updates one row. Keep that path direct.
    if rows.len() == 1 {
        repo.0.execute(
            "INSERT INTO import_rows(id,batch,doc) VALUES(?,?,?)
             ON CONFLICT(id) DO UPDATE SET doc=excluded.doc
             WHERE batch=excluded.batch AND doc<>excluded.doc",
            &[&first.id, &first.batch_id, &encode(first)?],
        )?;
    } else {
        for group in rows.chunks(CHUNK) {
            let mut pending = String::from("[");
            for row in group {
                let doc = encode(row)?;
                if pending.len() > 1 && pending.len() + doc.len() + 2 > MAX_BYTES {
                    flush(repo, &first.batch_id, &mut pending)?;
                    pending.clear();
                    pending.push('[');
                }
                if pending.len() > 1 {
                    pending.push(',');
                }
                pending.push_str(&doc);
            }
            flush(repo, &first.batch_id, &mut pending)?;
        }
    }
    // Progress is a logical save, independent of the number of chunks.
    repo.0.execute(
        "UPDATE import_batches SET version=version+1,progress_at=? WHERE id=?",
        &[
            &at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            &first.batch_id,
        ],
    )
}

fn flush(repo: &Store<impl Sql>, batch: &str, docs: &mut String) -> Result<()> {
    docs.push(']');
    repo.0.execute(
        "INSERT INTO import_rows(id,batch,doc)
         SELECT value->>'$.id', ?1, value FROM json_each(?2) WHERE true
         ON CONFLICT(id) DO UPDATE SET doc=excluded.doc
         WHERE batch=excluded.batch AND doc<>excluded.doc",
        &[batch, docs],
    )
}
