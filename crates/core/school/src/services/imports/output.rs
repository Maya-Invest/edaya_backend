use super::*;
use crate::domain::imports::ImportKind::*;
pub fn template(a: &Actor, k: ImportKind) -> Result<Table> {
    auth::write(a, k)?;
    Ok(Table {
        headers: k
            .template()
            .columns
            .iter()
            .filter(|c| !c.key.starts_with('_'))
            .map(|c| c.key.clone())
            .collect(),
        rows: vec![],
    })
}
fn label_key(key: &str) -> Option<&'static str> {
    Some(match key {
        "grade" => "gradeLevels",
        "class" => "classGroups",
        "subject" => "subjects",
        "discipline" => "academicDisciplines",
        "category" => "subjectCategories",
        "placement_status" => "placementStatuses",
        "student" => "students",
        "guardian" => "guardians",
        "teacher" => "teachers",
        "catalog_service" => "catalogServices",
        _ => return None,
    })
}
pub fn export(
    repo: &impl Imports,
    a: &Actor,
    k: ImportKind,
    y: YearId,
    after: Option<&str>,
    limit: usize,
    at: Instant,
) -> Result<(Table, Option<String>)> {
    auth::read(a, k.name())?;
    year(repo, &y)?;
    let p = a.profile();
    let b = Batch {
        id: String::new(),
        school_id: p.school_id.clone(),
        academic_year_id: y,
        created_by_staff_id: p.actor_id.clone(),
        created_by_subject_id: p.subject_id.clone(),
        default_on_existing: Mode::M,
        enrollment_effective_date: None,
        revision: 0,
        state: State::Draft,
        preview_digest: None,
        work_id: None,
        approval: None,
        created_at: at,
        updated_at: at,
    };
    let mut facts = Facts::new(repo, &b);
    let records: Vec<_> = facts
        .all(k.name())?
        .iter()
        .filter(|(id, _)| after.is_none_or(|v| id.as_str() > v))
        .take(limit + 1)
        .map(|(_, v)| v.clone())
        .collect();
    let columns: Vec<_> = k
        .template()
        .columns
        .iter()
        .filter(|c| {
            !matches!(
                c.key.as_str(),
                "row_id" | "source_id" | "_outcome" | "_issues" | "_source_file" | "_source_row"
            )
        })
        .collect();
    let mut rows = vec![];
    for orig in records.iter().take(limit) {
        let data = facts.projected(k, orig)?;
        let mut labels = HashMap::new();
        for c in &columns {
            let (Some(prefix), Some(field)) = (c.key.strip_suffix("_id"), &c.field) else {
                continue;
            };
            let (Some(key), Some(id)) = (label_key(prefix), data[field].as_str()) else {
                continue;
            };
            auth::read(a, key)?;
            if let Some(item) = facts.get(key, id)? {
                let label = item["name"].as_str().map(str::to_owned).unwrap_or_else(|| {
                    format!("{} {}", text(&item["firstName"]), text(&item["lastName"]))
                        .trim()
                        .into()
                });
                labels.insert(format!("_{prefix}_label"), json!(label));
            }
        }
        rows.push(
            columns
                .iter()
                .map(|c| match c.key.as_str() {
                    "target_id" => data["id"].clone(),
                    "on_existing" => json!(if matches!(k, Payments | Billing) {
                        "S"
                    } else {
                        "M"
                    }),
                    _ => {
                        let val = c
                            .field
                            .as_ref()
                            .map(|f| &data[f])
                            .or_else(|| labels.get(&c.key))
                            .unwrap_or(&Value::Null);
                        match val {
                            Value::String(s) if c.kind == "date" => {
                                json!(s.chars().take(10).collect::<String>())
                            }
                            Value::Array(items) => {
                                json!(items.iter().map(scalar).collect::<Vec<_>>().join(";"))
                            }
                            Value::Object(_) => Value::Null,
                            _ => val.clone(),
                        }
                    }
                })
                .collect(),
        );
    }
    let next = (records.len() > limit).then(|| text(&records[limit - 1]["id"]).to_string());
    Ok((
        Table {
            headers: columns.iter().map(|c| c.key.clone()).collect(),
            rows,
        },
        next,
    ))
}
fn correction(row: &Row, file: &FileRevision) -> Value {
    let mut v = row.values.clone();
    for issue in &row.issues {
        if issue.code == "IMPORT_COLUMN_UNSUPPORTED"
            && let Some(key) = &issue.column
        {
            v[key] = row.raw[key].clone()
        }
    }
    if row.current.is_some() || row.outcome.done() {
        v["target_id"] = json!(row.target_id)
    }
    v["_outcome"] = json!(row.outcome);
    v["_issues"] = json!(
        row.issues
            .iter()
            .map(|issue| {
                let mut s = issue.code.clone();
                if let Some(c) = &issue.column {
                    s.push(':');
                    s.push_str(c)
                }
                if let Some(c) = &issue.replacement_columns {
                    s.push_str(" → ");
                    s.push_str(&c.join(" / "))
                }
                s
            })
            .collect::<Vec<_>>()
            .join("; ")
    );
    v["_source_file"] = json!(file.file_name);
    v["_source_row"] = json!(row.source.row);
    if let (Some(p), Some(links)) = (&row.proposed, &row.resolved_references) {
        for col in &row.kind.template().columns {
            if let (Some(prefix), Some(field)) = (col.key.strip_suffix("_id"), &col.field)
                && links.values().any(|id| p[field] == *id)
            {
                v[&col.key] = p[field].clone();
                for suffix in ["name", "short_name", "identifier"] {
                    let name = format!("{prefix}_{suffix}");
                    if v.get(&name).is_some() {
                        if !blank(&v[&name]) {
                            v[format!("_{prefix}_label")] = v[&name].clone()
                        }
                        v[&name] = Value::Null;
                    }
                }
            }
        }
        for (name, field, aliases) in [
            ("student_ids", "studentIds", &["student_identifiers"][..]),
            (
                "discipline_ids",
                "disciplineIds",
                &["discipline_names", "discipline_short_names"][..],
            ),
        ] {
            if let Some(items) = p[field].as_array()
                && items.iter().all(|i| links.values().any(|id| i == id))
            {
                v[name] = json!(items.iter().map(text).collect::<Vec<_>>().join(";"));
                for alias in aliases {
                    if v.get(*alias).is_some() {
                        v[*alias] = Value::Null
                    }
                }
            }
        }
    }
    v
}
pub fn report(repo: &impl Imports, a: &Actor, batch: &str, id: &str) -> Result<Table> {
    let d = detail(repo, a, batch)?;
    let file = d
        .files
        .iter()
        .rev()
        .find(|f| f.file_id == id)
        .ok_or(violation("IMPORT_FILE_REFERENCE_INVALID"))?;
    let mut headers: Vec<_> = [
        "row_id",
        "target_id",
        "source_id",
        "on_existing",
        "_outcome",
        "_issues",
        "_source_file",
        "_source_row",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let mut values = vec![];
    for row in d.rows.iter().filter(|r| r.source.revision_id == file.id) {
        let v = correction(row, file);
        for key in v.as_object().ok_or(Error::Storage)?.keys() {
            if !headers.contains(key) {
                headers.push(key.clone())
            }
        }
        values.push(v);
    }
    let rows = values
        .iter()
        .map(|v| headers.iter().map(|key| v[key].clone()).collect())
        .collect();
    Ok(Table { headers, rows })
}
