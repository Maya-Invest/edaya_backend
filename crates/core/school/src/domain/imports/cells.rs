use super::*;
use serde_json::json;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn blank(v: &Value) -> bool {
    v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty())
}
pub fn reference_text(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .nfc()
        .collect()
}
// Use the same compatibility normalization as people::identifier when matching
// business identifiers. Opaque target and source IDs must remain exact.
pub(crate) fn identifier_key(s: &str) -> String {
    s.nfkc().collect::<String>().trim().to_ascii_uppercase()
}
fn header(s: &str) -> String {
    s.trim()
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .replace('-', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .to_lowercase()
}
pub fn import_date(s: &str) -> Result<String> {
    let s = s.trim();
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return Err(violation("IMPORT_DATE_FORMAT"));
    }
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| violation("IMPORT_DATE_INVALID"))?;
    Ok(s.to_owned())
}
fn replacements(k: ImportKind, key: &str) -> Vec<String> {
    let fields: &[&str] = match key {
        "code" if k.human() => &["identifier"],
        "code" => &["short_name"],
        "matricule" => &["identifier"],
        "national_matricule" | "matricule_national" | "nationalmatricule" | "matriculenational" => {
            &["global_identifier"]
        }
        "title" if k == ImportKind::Chapters => &["name"],
        "label" if k == ImportKind::PlacementStatuses => &["name"],
        "students" => &["student_ids", "student_identifiers"],
        "discipline_codes" => &[
            "discipline_ids",
            "discipline_names",
            "discipline_short_names",
        ],
        _ => {
            let prefix = key.strip_suffix("_code").unwrap_or(key);
            return k
                .template()
                .columns
                .iter()
                .filter(|c| {
                    matches!(
                        c.key.strip_prefix(prefix),
                        Some("_id" | "_identifier" | "_name" | "_short_name")
                    )
                })
                .map(|c| c.key.clone())
                .collect();
        }
    };
    fields.iter().map(|v| v.to_string()).collect()
}
pub struct Headers(Vec<(String, String, bool, Vec<String>)>);
impl Headers {
    pub fn parse(k: ImportKind, headers: &[String]) -> Result<Self> {
        let mut keys = std::collections::HashSet::new();
        let mut aliases = HashMap::new();
        for c in &k.template().columns {
            for s in std::iter::once(&c.key)
                .chain(c.field.iter())
                .chain(&c.aliases)
            {
                aliases.insert(header(s), &c.key);
            }
        }
        let mut result = vec![];
        for raw in headers {
            let id = header(raw);
            let found = aliases.get(&id);
            let key = found.copied().cloned().unwrap_or(id);
            if !keys.insert(key.clone()) {
                return Err(violation("IMPORT_DUPLICATE_HEADERS"));
            }
            let obsolete = if found.is_none() {
                replacements(k, &key)
            } else {
                vec![]
            };
            result.push((raw.clone(), key, found.is_some(), obsolete))
        }
        Ok(Self(result))
    }
    pub fn cells(&self, cells: Vec<Value>) -> (Value, Value, Vec<Issue>) {
        let (mut raw, mut values, mut issues) = (json!({}), json!({}), vec![]);
        for ((name, key, known, obsolete), cell) in self
            .0
            .iter()
            .zip(cells.into_iter().chain(std::iter::repeat(Value::Null)))
        {
            raw[name] = cell.clone();
            if *known {
                values[key] = cell
            } else if !blank(&cell) || !obsolete.is_empty() {
                let mut issue = Issue::error("IMPORT_COLUMN_UNSUPPORTED").at(name);
                issue.replacement_columns = (!obsolete.is_empty()).then(|| obsolete.clone());
                issues.push(issue)
            }
        }
        (raw, values, issues)
    }
}
pub fn scalar(v: &Value) -> String {
    if v.is_null() {
        String::new()
    } else if let Some(s) = v.as_str() {
        s.to_string()
    } else {
        v.to_string()
    }
}
pub fn resolve_mode(v: &Value, default: Mode) -> Result<Mode> {
    match scalar(v).trim().to_ascii_uppercase().as_str() {
        "" => Ok(default),
        "S" => Ok(Mode::S),
        "M" => Ok(Mode::M),
        "O" => Ok(Mode::O),
        _ => Err(violation("IMPORT_ON_EXISTING_INVALID")),
    }
}
fn normalize_string(field: &str, v: &str) -> String {
    if field == "sourceFullName" {
        return v.into();
    }
    let s = v.trim();
    if matches!(field, "phone" | "alternativePhone")
        && let Some(t) = s.strip_prefix('#')
    {
        return format!("+{t}");
    }
    match (field, s.to_lowercase().as_str()) {
        ("method", "cash" | "especes" | "espèces") => "cash",
        ("method", "card" | "carte") => "card",
        ("method", "bank_transfer" | "virement") => "bank_transfer",
        ("method", "mobile" | "mobile_money") => "mobile_money",
        ("method", "other" | "autre") => "other",
        ("profileRole", "secrétaire") => "secretary",
        ("profileRole", "directeur adjoint" | "deputy director") => "deputy_director",
        ("profileRole", "directeur des études" | "director of studies") => "studies_director",
        ("profileRole", "cpe / vie scolaire" | "pastoral / student life") => "cpe",
        ("profileRole", "principal" | "administrator") => "directeur",
        ("profileRole", "éducateur" | "educator") => "educateur",
        ("profileRole", "comptable") => "accountant",
        ("profileRole", "informaticien" | "it administrator" | "it admin") => "it_admin",
        _ => s,
    }
    .into()
}
fn number(s: &str) -> Result<Value> {
    let digits = s.strip_prefix('-').unwrap_or(s);
    let bad = || violation("IMPORT_NUMBER_INVALID");
    if digits
        .split('.')
        .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(bad());
    }
    let n = s.parse::<f64>().map_err(|_| bad())?;
    if !n.is_finite() {
        return Err(bad());
    }
    Ok(if n.fract() == 0.0 && n.abs() <= 9007199254740991.0 {
        json!(n as i64)
    } else {
        json!(n)
    })
}
impl Row {
    // Keep diagnostics tied to the submitted header, including localized aliases.
    // If a required field was omitted, suggest the canonical template column.
    pub(crate) fn column_for<'a>(&'a self, field: &'a str) -> &'a str {
        let Some(col) = self
            .kind
            .template()
            .columns
            .iter()
            .find(|col| col.field.as_deref() == Some(field) || col.key == field)
        else {
            return field;
        };
        if self.raw.get(&col.key).is_some() {
            return &col.key;
        }
        self.raw
            .as_object()
            .and_then(|cells| {
                cells.keys().find(|name| {
                    let key = header(name);
                    key == col.key
                        || col.field.as_ref().is_some_and(|f| header(f) == key)
                        || col.aliases.iter().any(|alias| header(alias) == key)
                })
            })
            .map_or(&col.key, String::as_str)
    }
}

fn normalize_cell(field: &str, kind: &str, cell: &Value, at: Instant) -> Result<Value> {
    if blank(cell) {
        return Ok(Value::Null);
    }
    let raw = scalar(cell);
    let s = raw.trim();
    Ok(match kind {
        "text" => json!(normalize_string(field, &raw)),
        "date" => {
            let d = import_date(s)?;
            if field == "birthDate" && d > at.date_naive().to_string() {
                return Err(violation("IMPORT_BIRTH_DATE_FUTURE"));
            }
            json!(d)
        }
        "boolean" => match s.to_lowercase().as_str() {
            "true" | "1" | "oui" => json!(true),
            "false" | "0" | "non" => json!(false),
            _ => return Err(violation("IMPORT_BOOLEAN_INVALID")),
        },
        "number" => number(s)?,
        _ => serde_json::from_str(s).map_err(|_| violation("IMPORT_JSON_INVALID"))?,
    })
}

pub(crate) fn normalize_cells(
    k: ImportKind,
    values: &Value,
    at: Instant,
) -> std::result::Result<Value, (Error, &'static str)> {
    let mut data = json!({});
    for col in &k.template().columns {
        let (Some(field), Some(cell)) = (&col.field, values.get(&col.key)) else {
            continue;
        };
        data[field] =
            normalize_cell(field, &col.kind, cell, at).map_err(|e| (e, field.as_str()))?;
    }
    Ok(data)
}

pub fn normalized(k: ImportKind, values: &Value, at: Instant) -> Result<Value> {
    normalize_cells(k, values, at).map_err(|(err, _)| err)
}
pub fn merge(k: ImportKind, mut existing: Value, incoming: &Value, mode: Mode) -> Result<Value> {
    if mode == Mode::S {
        return Ok(existing);
    }
    for (key, cell) in incoming.as_object().ok_or(Error::Storage)? {
        if blank(cell) {
            if mode == Mode::M || (k.human() && key == "identifier") {
                continue;
            }
            if key == "shortName"
                || !k
                    .template()
                    .columns
                    .iter()
                    .any(|c| c.field.as_ref() == Some(key) && c.nullable)
            {
                return Err(violation("IMPORT_REQUIRED_BLANK"));
            }
        }
        existing[key] = cell.clone();
    }
    Ok(existing)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_and_obsolete_fields() {
        assert!(
            Headers::parse(ImportKind::Students, &["prénom".into(), "firstName".into()]).is_err()
        );
        let h = Headers::parse(
            ImportKind::Students,
            &["Prénom".into(), "Matricule".into(), "is-repeating".into()],
        )
        .unwrap();
        let (raw, v, issues) = h.cells(vec![json!("Léa"), Value::Null, json!("non")]);
        assert_eq!(raw["Prénom"], v["first_name"]);
        assert_eq!(
            issues[0].replacement_columns.as_ref().unwrap(),
            &["identifier"]
        );
        let d = normalized(ImportKind::Students, &v, Instant::UNIX_EPOCH).unwrap();
        assert_eq!(d["isRepeating"], false);
    }
    #[test]
    fn blanks_dates_and_zero() {
        let k = ImportKind::Classes;
        let first = json!({"name":"X","capacity":25});
        let supplied = json!({"name":null,"capacity":0});
        assert_eq!(
            merge(k, first.clone(), &supplied, Mode::M).unwrap(),
            json!({"name":"X","capacity":0})
        );
        assert!(merge(k, first.clone(), &supplied, Mode::O).is_err());
        assert_eq!(merge(k, first.clone(), &supplied, Mode::S).unwrap(), first);
        assert!(import_date("2026-02-29").is_err());
        assert!(import_date("2028-02-29").is_ok());
    }
}
