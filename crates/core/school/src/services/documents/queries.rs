use super::*;
use std::collections::{HashMap, hash_map::Entry};

pub fn catalog(repo: &impl Documents, s: &Session) -> Result<Vec<&'static Template>> {
    Ok(repo
        .templates()?
        .iter()
        .filter(|v| v.visible(s.actor.profile().kind))
        .collect())
}

// Reuse class records within one request only. Each document still goes
// through the template, role, annual report and logbook checks.
#[derive(Default)]
struct Classes(HashMap<ClassId, Class>);

impl Classes {
    fn get(&mut self, repo: &impl Documents, row: &Projection) -> Result<Option<&Class>> {
        let Some(id) = &row.class_group_id else {
            return Ok(None);
        };
        Ok(Some(match self.0.entry(id.clone()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(repo.class(id)?),
        }))
    }
}

pub fn list(repo: &impl Documents, s: &Session, q: Query) -> Result<Vec<Projection>> {
    let mut classes = Classes::default();
    let mut out = vec![];
    for v in repo.projections(&q)? {
        let class = classes.get(repo, &v)?;
        if access::permitted_in(repo, &s.actor, &v, class, false)? {
            out.push(v)
        }
    }
    Ok(out)
}

fn projection(repo: &impl Documents, id: &str) -> Result<Projection> {
    repo.projection(id)?.ok_or(Error::Forbidden)
}

pub fn get(repo: &impl Documents, s: &Session, id: &str) -> Result<Projection> {
    let row = projection(repo, id)?;
    if !permitted(repo, &s.actor, &row, false)? {
        return Err(Error::Forbidden);
    }
    Ok(row)
}

pub const PAPER_PAGE_SIZE: usize = 30;

pub fn papers(
    repo: &impl Documents,
    s: &Session,
    q: &documents::Selection,
    after: &str,
) -> Result<Vec<Projection>> {
    s.actor.require_child(&q.student_id)?;
    if s.actor.year().is_some_and(|y| y != &q.academic_year_id) {
        return Err(Error::Forbidden);
    }
    let rows = repo.family_papers(
        &q.student_id,
        &q.academic_year_id,
        after,
        PAPER_PAGE_SIZE + 1,
    )?;
    // Fail closed if a stale index entry disagrees with the issuance.
    if rows.iter().any(|r| {
        !r.paper()
            || r.student_id.as_ref() != Some(&q.student_id)
            || r.academic_year_id != q.academic_year_id
    }) {
        return Err(Error::Forbidden);
    }
    Ok(rows)
}

fn artifact<'a>(
    repo: &impl Documents,
    s: &Session,
    row: &'a Projection,
    classes: &mut Classes,
) -> Result<&'a str> {
    let class = classes.get(repo, row)?;
    if !access::permitted_in(repo, &s.actor, row, class, false)?
        || row.status != "ready"
        || (s.actor.profile().kind != Kind::Guardian
            && !access::permitted_in(repo, &s.actor, row, class, true)?)
    {
        return Err(Error::Forbidden);
    }
    row.artifact_attachment_id
        .as_deref()
        .ok_or(Error::Forbidden)
}

fn belongs_to(file: &Attachment, issuance: &str) -> bool {
    file.purpose == "document.issuance" && file.owner_id == issuance
}

pub fn download(repo: &impl Documents, s: &Session, id: &str) -> Result<Attachment> {
    let row = projection(repo, id)?;
    let file_id = artifact(repo, s, &row, &mut Classes::default())?;
    repo.attachment(file_id)?
        .filter(|a| belongs_to(a, id))
        .ok_or(Error::Forbidden)
}

pub fn bundle(repo: &impl Documents, s: &Session, ids: &[String]) -> Result<Vec<Attachment>> {
    if !(1..=50).contains(&ids.len()) {
        return Err(Error::Invalid("Invalid document bundle"));
    }
    let rows = repo.projections_by_id(ids)?;
    let by_id: HashMap<_, _> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut classes = Classes::default();
    let mut artifacts = Vec::with_capacity(ids.len());
    for id in ids {
        let row = by_id.get(id.as_str()).ok_or(Error::Forbidden)?;
        artifacts.push(artifact(repo, s, row, &mut classes)?.to_owned());
    }
    // A bundle preserves request order and repetitions. Reject the entire
    // request if even one authorized issuance has a detached or mismatched file.
    let files: HashMap<_, _> = repo
        .attachments(&artifacts)?
        .into_iter()
        .map(|f| (f.id.clone(), f))
        .collect();
    ids.iter()
        .zip(artifacts)
        .map(|(id, key)| {
            files
                .get(&key)
                .filter(|f| belongs_to(f, id))
                .cloned()
                .ok_or(Error::Forbidden)
        })
        .collect()
}

pub fn file(repo: &impl Documents, s: &Session, id: &str) -> Result<Attachment> {
    let file = repo.attachment(id)?.ok_or(Error::Missing)?;
    if file.purpose == "document.issuance" {
        let row = projection(repo, &file.owner_id)?;
        if artifact(repo, s, &row, &mut Classes::default())? != file.id
            || !belongs_to(&file, &row.id)
        {
            return Err(Error::Forbidden);
        }
        return Ok(file);
    }
    files::authorized_file(repo, s, file)
}
