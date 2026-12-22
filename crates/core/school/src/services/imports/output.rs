use super::*;
use crate::domain::imports::ImportKind::*;
use std::collections::BTreeSet;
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
    let records = repo.import_page(k, &b.academic_year_id, after, limit + 1)?;
    let mut facts = Facts::for_export(repo, &b, k, &records[..limit.min(records.len())])?;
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
// An ambiguous reference (and older unresolved references) carries a
// serialized resolution key. Keep that key in the API, not in the workbook.
fn reference_columns(kind: ImportKind, column: &str) -> String {
    let columns = &kind.template().columns;
    if let Ok(parts) = serde_json::from_str::<Value>(column)
        && let Some(assertions) = parts[1].as_array()
    {
        let mut names = vec![];
        for assertion in assertions {
            let suffix = match text(&assertion["field"]) {
                "id" => "_id",
                "identifier" => "_identifier",
                "name" => "_name",
                "shortName" => "_short_name",
                _ => continue,
            };
            for c in columns {
                let key = c.key.strip_suffix('s').unwrap_or(&c.key);
                if let Some(prefix) = key.strip_suffix(suffix)
                    && label_key(prefix).is_some_and(|kind| parts[0] == kind)
                {
                    names.push(c.key.as_str());
                }
            }
        }
        return names.join(" / ");
    }
    column.to_owned()
}

fn report_issue(kind: ImportKind, aliases: &HashMap<String, &str>, issue: &Issue) -> String {
    let mut s = issue.code.clone();
    if let Some(column) = &issue.column {
        let name = if issue.code.starts_with("IMPORT_REFERENCE_") && column.starts_with('[') {
            reference_columns(kind, column)
        } else {
            aliases.get(column).copied().unwrap_or(column).to_owned()
        };
        if !name.is_empty() {
            s.push(':');
            s.push_str(&name);
        }
    }
    if let Some(columns) = &issue.replacement_columns {
        s.push_str(" → ");
        s.push_str(&columns.join(" / "));
    } else {
        let hint = match issue.code.as_str() {
            "IMPORT_REFERENCE_UNRESOLVED" => "Vérifiez la référence / Check the reference",
            "IMPORT_REFERENCE_AMBIGUOUS" => "Choisissez dans l’aperçu / Select in preview",
            "IMPORT_REFERENCE_CONFLICTING" => "Utilisez une seule référence / Use one reference",
            "IMPORT_DATE_FORMAT" | "IMPORT_DATE_INVALID" => "AAAA-MM-JJ / YYYY-MM-DD",
            "IMPORT_BOOLEAN_INVALID" => "true / false",
            "IMPORT_ENROLLMENT_DATE_REQUIRED" => "enrollment_effective_date",
            _ => return s,
        };
        s.push_str(" → ");
        s.push_str(hint);
    }
    s
}

fn correction(row: Row, file: &FileRevision, aliases: &HashMap<String, &str>) -> Value {
    let mut v = row.values;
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
            .map(|issue| report_issue(row.kind, aliases, issue))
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
    let mut lines: Vec<_> = d
        .rows
        .into_iter()
        .filter(|r| r.source.revision_id == file.id)
        .collect();
    lines.sort_unstable_by_key(|r| r.source.row);
    // Diagnostics use uploaded aliases but corrections use template keys.
    // Each revision has a single header row, so build the mapping once.
    let mut aliases = HashMap::new();
    if let Some(row) = lines.first() {
        for c in &file.kind.template().columns {
            let name = row.column_for(&c.key);
            if name != c.key {
                aliases.insert(name.to_owned(), c.key.as_str());
            }
        }
    }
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
    let mut keys = BTreeSet::new();
    let mut values = Vec::with_capacity(lines.len());
    for row in lines {
        let v = correction(row, file, &aliases);
        for key in v.as_object().ok_or(Error::Storage)?.keys() {
            if !keys.contains(key) {
                keys.insert(key.clone());
            }
        }
        values.push(v);
    }
    // Preserve the control columns, then list supplied fields alphabetically.
    // Absent business fields must stay omitted to avoid clearing them on overwrite.
    for header in &headers {
        keys.remove(header);
    }
    headers.extend(keys);
    let rows = values
        .into_iter()
        .map(|mut v| {
            headers
                .iter()
                .map(|key| v.get_mut(key).map(Value::take).unwrap_or_default())
                .collect()
        })
        .collect();
    Ok(Table { headers, rows })
}
