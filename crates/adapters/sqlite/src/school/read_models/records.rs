use crate::{Sql, Store, common::encode};
use edaya_school::domain::{Error, Result};

use edaya_school::ports::read_models::{
    Collection, Comparison, Condition, Query, Reader, Records, Selection,
};
use serde_json::{Value, json};

fn column(collection: Collection, field: &str) -> Result<String> {
    if !field.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(Error::Storage);
    }
    // Use the same generated columns as the indexes and visibility predicates.
    Ok(match (collection, field) {
        (_, "id") => "r.id".into(),
        (Collection::Links, "guardianId") => "r.guardian".into(),
        (Collection::Links | Collection::Enrollments | Collection::Marks, "studentId") => {
            "r.student".into()
        }
        (Collection::Enrollments | Collection::Sheets, "classGroupId") => "r.class".into(),
        (Collection::Enrollments, "status") => "r.status".into(),
        (Collection::Marks, "sheetId") => "r.sheet".into(),
        (Collection::Sheets, "date") => "r.day".into(),
        (Collection::Sheets, "kind") => "r.kind".into(),
        _ => format!("(r.doc->>'$.{field}')"),
    })
}

fn predicate(
    column: &impl Fn(&str) -> Result<String>,
    c: Condition,
    values: &mut Vec<Value>,
    unicode: &mut impl FnMut(&str, &str) -> Result<Vec<String>>,
) -> Result<String> {
    let many = matches!(c, Condition::All(_));
    let mut parameter = |v: Value| {
        let index = values.len();
        values.push(v);
        format!("(?2->>'$[{index}]')")
    };
    Ok(match c {
        Condition::Flag(f, v) => format!("{} = {}", column(f)?, parameter(json!(v))),
        Condition::All(items) | Condition::Any(items) => {
            if items.is_empty() {
                return Ok(if many { "1" } else { "0" }.to_owned());
            }
            let parts = items
                .into_iter()
                .map(|i| predicate(column, i, values, unicode))
                .collect::<Result<Vec<_>>>()?;
            format!("({})", parts.join(if many { " AND " } else { " OR " }))
        }
        Condition::Not(inside) => format!("NOT ({})", predicate(column, *inside, values, unicode)?),
        Condition::Compare(f, op, v) => {
            let operator = match op {
                Comparison::Equal => "=",
                Comparison::NotEqual => "<>",
                Comparison::Greater => ">",
                Comparison::Less => "<",
                Comparison::AtLeast => ">=",
                Comparison::AtMost => "<=",
            };
            format!("{} {} {}", column(f)?, operator, parameter(json!(v)))
        }
        Condition::In(f, list) => format!(
            "{} IN (SELECT value FROM json_each({}))",
            column(f)?,
            parameter(json!(list))
        ),
        Condition::Contains(f, text) => {
            let key = column(f)?;
            let needle = text.to_lowercase();
            if needle.is_empty() {
                return Ok(format!("{key} IS NOT NULL"));
            }
            let matches = unicode(&key, &needle)?;
            let search = parameter(json!(needle));
            let found = parameter(json!(matches));
            format!(
                "(instr(lower({key}),{search}) OR {key} IN (SELECT value FROM json_each({found})))"
            )
        }
        Condition::Exists(f) => format!("{} IS NOT NULL", column(f)?),
    })
}

/// Generate counts and pages from one authorized source. Catalog records
/// preserve insertion order and incident entities break equal keys by ID.
pub(in crate::school) fn page_sql(
    db: &impl Sql,
    source: &str,
    scope: &str,
    column: impl Fn(&str) -> Result<String>,
    tie: &str,
    q: Query,
) -> Result<(String, String)> {
    // SQLite lower() only folds ASCII. For explicit substring filters read
    // distinct non-ASCII strings within the same grants once per field.
    let mut texts = std::collections::BTreeMap::new();
    let mut unicode = |key: &str, needle: &str| {
        let entry = texts.entry(key.to_owned());
        let candidates = match entry {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let sql = format!(
                    "SELECT DISTINCT {key} AS doc FROM {source}
                    AND length(CAST({key} AS BLOB))>length({key})"
                );
                e.insert(db.documents(&sql, &[scope])?)
            }
        };
        Ok(candidates
            .iter()
            .filter(|s| s.to_lowercase().contains(needle))
            .cloned()
            .collect())
    };
    let mut values = vec![];
    let filter = predicate(&column, q.filter, &mut values, &mut unicode)?;
    // Keep both parameters bound when the filter consists entirely of null checks.
    let source = format!("{source} AND ?2 IS NOT NULL AND ({filter})");
    let values = encode(&values)?;
    if q.count {
        return Ok((
            format!("SELECT CAST(count(*) AS TEXT) AS doc FROM {source}"),
            values,
        ));
    }
    let mut order = vec![];
    for (key, desc) in q.order {
        order.push(format!(
            "{} {}",
            column(key)?,
            if desc { "DESC" } else { "ASC" }
        ))
    }
    order.push(tie.to_owned());
    let sql = format!(
        "SELECT r.doc FROM {source} ORDER BY {} LIMIT {} OFFSET {}",
        order.join(","),
        q.limit,
        q.offset
    );
    Ok((sql, values))
}

impl<D: Sql> Reader for Store<D> {
    fn records(&self, c: Collection, access: Selection, q: Query) -> Result<Records> {
        let scope = scope_json(&access).to_string();
        let count = q.count;
        let (sql, values) = page_sql(&self.0, visible(c), &scope, |f| column(c, f), "r.rowid", q)?;
        let args = [scope.as_str(), values.as_str()];
        if count {
            return self
                .query(&sql, &args)?
                .pop()
                .map(Records::Count)
                .ok_or(Error::Storage);
        }
        match c {
            Collection::Invitations => Ok(Records::Invitations(self.query(&sql, &args)?)),
            Collection::Guardians => Ok(Records::Guardians(self.query(&sql, &args)?)),
            Collection::Links => Ok(Records::Links(self.query(&sql, &args)?)),
            Collection::Marks => Ok(Records::Marks(self.query(&sql, &args)?)),
            Collection::Sheets => Ok(Records::Sheets(self.query(&sql, &args)?)),
            Collection::Students => Ok(Records::Students(self.query(&sql, &args)?)),
            Collection::Enrollments => Ok(Records::Enrollments(self.query(&sql, &args)?)),
        }
    }
}

pub(in crate::school) fn scope_json(access: &Selection) -> Value {
    let years = year_grants(&access.enrollment_scopes);
    json!({"guardian":access.guardian,"all":access.scope.all,"ids":access.scope.ids,"classes":access.scope.classes,"years":years})
}

pub(in crate::school) fn visible(c: Collection) -> &'static str {
    match c{
            Collection::Sheets=>"attendance_sheets r JOIN classes c ON c.id=r.class WHERE EXISTS(
                SELECT 1 FROM json_each(?1,'$.years') y WHERE y.value->>'$.id'=c.year AND
                (y.value->>'$.all' OR c.id IN(SELECT value FROM json_each(y.value,'$.classes'))))",
            Collection::Marks=>"attendance_marks r JOIN attendance_sheets sh ON sh.id=r.sheet JOIN classes c ON c.id=sh.class WHERE EXISTS(
                SELECT 1 FROM json_each(?1,'$.years') y WHERE y.value->>'$.id'=c.year AND
                (y.value->>'$.all' OR r.student IN(SELECT value FROM json_each(y.value,'$.ids')) OR c.id IN(SELECT value FROM json_each(y.value,'$.classes'))))",
            Collection::Invitations=>"profile_invitations r WHERE ?1->>'$.all'",
            Collection::Guardians=>"guardians r WHERE (?1->>'$.guardian' IS NULL OR r.id=?1->>'$.guardian')
              AND (?1->>'$.all' OR EXISTS(SELECT 1 FROM guardian_links l WHERE l.guardian=r.id
                AND (l.student IN (SELECT value FROM json_each(?1,'$.ids')) OR
                l.student IN (SELECT student FROM enrollments WHERE status='active' AND class IN (SELECT value FROM json_each(?1,'$.classes'))))))",
            Collection::Links=>"guardian_links r WHERE (?1->>'$.guardian' IS NULL OR r.guardian=?1->>'$.guardian')
              AND (?1->>'$.all' OR r.student IN (SELECT value FROM json_each(?1,'$.ids')) OR
                r.student IN (SELECT student FROM enrollments WHERE status='active' AND class IN (SELECT value FROM json_each(?1,'$.classes'))))",
            Collection::Students=>"students r WHERE (?1->>'$.all' OR r.id IN (SELECT value FROM json_each(?1,'$.ids')) OR
              r.id IN (SELECT student FROM enrollments WHERE status='active' AND class IN (SELECT value FROM json_each(?1,'$.classes'))))",
            Collection::Enrollments=>"enrollments r WHERE json_extract(r.doc,'$.academicYearId') IN
                (SELECT value->>'$.id' FROM json_each(?1,'$.years')) AND EXISTS (
                SELECT 1 FROM json_each(?1,'$.years') y WHERE y.value->>'$.id'=r.doc->>'$.academicYearId'
                AND (y.value->>'$.all' OR r.student IN (SELECT value FROM json_each(y.value,'$.ids'))
                OR r.class IN (SELECT value FROM json_each(y.value,'$.classes'))))"
        }
}

pub(in crate::school) fn year_grants(
    scopes: &edaya_school::ports::read_models::YearScopes,
) -> Vec<Value> {
    scopes.iter().map(|(year,grant)|json!({"id":year,"all":grant.all,"ids":grant.ids,"classes":grant.classes})).collect()
}
