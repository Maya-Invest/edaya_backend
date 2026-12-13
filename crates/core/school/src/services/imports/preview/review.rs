use super::*;

pub(super) fn review<R: Imports>(repo: &R, a: &Actor, b: &Batch, at: Instant) -> Result<Vec<Row>> {
    let mut facts = Facts::new(repo, b);
    let files = repo.import_files(&b.id)?;
    let latest: HashMap<_, _> = files.iter().map(|f| (&f.file_id, &f.id)).collect();
    let mut rows = repo.import_rows(&b.id)?;
    rows.retain(|r| latest.get(&r.source.file_id) == Some(&&r.source.revision_id));
    rows.sort_by(|x, y| {
        x.kind
            .template()
            .rank
            .cmp(&y.kind.template().rank)
            .then(x.id.cmp(&y.id))
    });
    let mut supplied = HashMap::new();
    let human_key = |r: &Row| {
        (
            r.kind,
            scalar(&r.values["identifier"]).trim().to_uppercase(),
        )
    };
    for r in rows
        .iter()
        .filter(|r| r.kind.human() && !blank(&r.values["identifier"]))
    {
        *supplied.entry(human_key(r)).or_insert(0) += 1;
    }
    let mut start = 0;
    while start < rows.len() {
        let k = rows[start].kind;
        let end = start + rows[start..].iter().take_while(|r| r.kind == k).count();
        let sources: Vec<_> = rows[start..end]
            .iter()
            .map(|r| r.source_key.as_str())
            .collect();
        let identities = repo.import_identities(k, &sources)?;
        let mut prepared = Vec::new();
        for r in &mut rows[start..end] {
            r.current = None;
            r.proposed = None;
            r.collection = None;
            r.result = None;
            r.dependencies.clear();
            r.resolved_references = Some(Links::new());
            r.issues.retain(|i| i.code == "IMPORT_COLUMN_UNSUPPORTED");
            if supplied.get(&human_key(r)).is_some_and(|n| *n > 1) {
                r.issues
                    .push(Issue::error("IMPORT_DUPLICATE_TARGET").at("identifier"))
            }
            match resolve_mode(&r.values["on_existing"], b.default_on_existing) {
                Ok(mode) => r.effective_mode = mode,
                Err(e) => r.issues.push(Issue::from(e).at("on_existing")),
            }
            if !r.issues.is_empty() {
                r.outcome = Outcome::Blocked;
                continue;
            }
            let identity = identities.get(&r.source_key);
            match facts.prepare(a, r, identity, at) {
                Ok(()) => {
                    r.operation_id = repo.import_id();
                    prepared.push(r);
                }
                Err(e) if e.code == "IMPORT_TRANSIENT_FAILURE" => return Err(Error::Storage),
                Err(e) => r.block(e),
            }
        }
        // Restore only exact (row, input digest) matches before staging
        // dependencies or checking for duplicate targets.
        let keys: Vec<_> = prepared
            .iter()
            .map(|r| (r.id.as_str(), r.input_digest.as_str()))
            .collect();
        let mut outcomes = repo.import_outcomes(&keys)?;
        for r in prepared {
            if let Some(done) = outcomes.remove(&r.id) {
                r.outcome = done.outcome;
                r.target_id = done.target_id;
                r.result = done.result;
                r.operation_id = done.operation_id;
            }
        }
        if k.named() {
            for i in start..end {
                let row = &rows[i];
                if row.current.is_some()
                    || row.target_decision.as_deref() == Some("create")
                    || row.outcome != Outcome::Pending
                {
                    continue;
                }
                let Some(v) = &row.proposed else { continue };
                let scope = |w: &Value| match k {
                    Subjects => w["gradeLevelId"] == v["gradeLevelId"],
                    Chapters => w["subjectId"] == v["subjectId"],
                    _ => true,
                };
                let mut ids = BTreeSet::new();
                let mut staged = false;
                for field in ["name", "shortName"] {
                    let s = normalized_key(field, &v[field]);
                    for id in facts.matching(k.name(), field, &s)? {
                        if id != row.target_id && scope(&facts.records[k.name()][&id]) {
                            ids.insert(id);
                        }
                    }
                    staged |= rows[start..end].iter().any(|other| {
                        other.target_id != row.target_id
                            && other.proposed.as_ref().is_some_and(|data| {
                                scope(data) && normalized_key(field, &data[field]) == s
                            })
                    });
                }
                if staged || !ids.is_empty() {
                    rows[i].block(
                        Issue::error("IMPORT_TARGET_DECISION_REQUIRED")
                            .at("target")
                            .choices(ids.into_iter().collect()),
                    )
                }
            }
        }
        let mut seen = HashMap::new();
        let mut dup = HashSet::new();
        for r in &rows[start..end] {
            let Some(data) = &r.proposed else { continue };
            let fields = k.business_key();
            let mut keys = vec![format!("target:{}", r.target_id)];
            if !fields.is_empty() {
                keys.push(format!(
                    "business:{}",
                    fields
                        .iter()
                        .map(|f| text(&data[*f]).trim().to_uppercase())
                        .collect::<Vec<_>>()
                        .join("\0")
                ))
            }
            for key in keys {
                if let Some(prev) = seen.insert(key, r.id.as_str()) {
                    dup.insert(prev);
                    dup.insert(r.id.as_str());
                }
            }
        }
        let duplicates: Vec<_> = rows[start..end]
            .iter()
            .map(|r| dup.contains(r.id.as_str()))
            .collect();
        for (r, duplicate) in rows[start..end].iter_mut().zip(duplicates) {
            if duplicate && r.outcome == Outcome::Pending {
                r.block(Issue::error("IMPORT_DUPLICATE_TARGET"))
            }
            if matches!(
                k,
                AcademicDisciplines
                    | PlacementStatuses
                    | Classes
                    | Subjects
                    | Students
                    | Teachers
                    | Staff
                    | Guardians
                    | Billing
            ) {
                facts.stage(r)?
            }
        }
        start = end;
    }
    capacity(&mut facts, &mut rows)?;
    collections(&mut facts, &mut rows)?;
    let mut blocked = HashSet::new();
    for row in &mut rows {
        if row.outcome == Outcome::Pending && row.dependencies.iter().any(|id| blocked.contains(id))
        {
            row.block(Issue::error("IMPORT_DEPENDENCY_BLOCKED"))
        }
        if row.outcome.stopped() {
            blocked.insert(row.id.clone());
        }
    }
    Ok(rows)
}
pub(in crate::services::imports) fn capacity(
    facts: &mut Facts<impl Imports>,
    rows: &mut [Row],
) -> Result<()> {
    let mut classes: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if r.kind != Students || r.outcome != Outcome::Pending {
            continue;
        }
        if let Some(id) = r.proposed.as_ref().and_then(|v| v["classGroupId"].as_str())
            && r.current
                .as_ref()
                .is_none_or(|v| v["classGroupId"] != id && r.effective_mode != Mode::S)
        {
            classes.entry(id.into()).or_default().push(i)
        }
    }
    for (id, indices) in classes {
        let Some(group) = facts.get("classGroups", &id)? else {
            continue;
        };
        let Some(limit) = group["capacity"].as_u64() else {
            continue;
        };
        let mut students: HashSet<_> = facts
            .all("enrollments")?
            .values()
            .filter(|v| v["classGroupId"] == id && v["status"] == "active")
            .map(|v| text(&v["studentId"]))
            .collect();
        students.extend(indices.iter().map(|i| rows[*i].target_id.as_str()));
        if students.len() as u64 > limit {
            for i in indices {
                rows[i].block(Issue::error("IMPORT_CLASS_CAPACITY_CONFLICT").at("class"))
            }
        }
    }
    Ok(())
}
fn collections(facts: &mut Facts<impl Imports>, rows: &mut [Row]) -> Result<()> {
    let declarations: BTreeSet<_> = rows
        .iter()
        .filter(|r| r.kind == GuardianRelationships && r.effective_mode == Mode::O)
        .filter_map(|r| {
            r.proposed
                .as_ref()
                .filter(|v| v["completeCollection"] == true)
                .map(|v| (r.source.file_id.clone(), text(&v["guardianId"]).to_owned()))
        })
        .collect();
    for (file, owner) in declarations {
        let group: Vec<_> = rows
            .iter_mut()
            .filter(|r| {
                r.source.file_id == file
                    && r.proposed.as_ref().is_none_or(|v| v["guardianId"] == owner)
            })
            .collect();
        if group
            .iter()
            .any(|r| r.effective_mode != Mode::O || r.outcome.stopped())
        {
            for r in group.into_iter().filter(|r| r.outcome == Outcome::Pending) {
                r.outcome = Outcome::DependencyBlocked;
                r.issues
                    .push(Issue::error("IMPORT_COMPLETE_COLLECTION_REVIEW_REQUIRED"))
            }
            continue;
        }
        let before = facts
            .all("guardianLinks")?
            .values()
            .filter(|link| link["guardianId"] == owner)
            .cloned()
            .collect();
        let collection = Collection {
            owner_id: owner,
            member_ids: group.iter().map(|r| r.id.clone()).collect(),
            before,
        };
        for r in group {
            r.collection = Some(collection.clone())
        }
    }
    Ok(())
}
