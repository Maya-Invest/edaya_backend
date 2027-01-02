use super::records;
use crate::school::search::{plain, unaccented};
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{Class, Error, Result, Student, StudentId};

use edaya_school::domain::read_models::directory::*;
use edaya_school::ports::read_models::{Directory, Visibility};
use serde_json::json;

// Compute the order once per edit. Filtering and pagination must agree about
// the order of an entire school, including names outside the requested page.
pub(in crate::school) fn class_row(class: &Class) -> Result<(&Class, String, String)> {
    Ok((
        class,
        french_sort_key(&class.name)?,
        french_sort_key(class.id.as_str())?,
    ))
}

fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect()
}

pub(in crate::school) fn write_student(db: &impl Sql, s: &Student, update: bool) -> Result<()> {
    let first = s.first_name.to_lowercase();
    let last = s.last_name.to_lowercase();
    let identifier = s
        .identifier
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let sql = if update {
        "UPDATE students SET doc=?1, name_key=?2, reverse_key=?3, identifier_key=?4, compact_key=?5, global_key=?6, sort_key=?7 WHERE id=(?1->>'$.id')"
    } else {
        "INSERT INTO students(doc,name_key,reverse_key,identifier_key,compact_key,global_key,sort_key) VALUES(?,?,?,?,?,?,?)"
    };
    db.execute(
        sql,
        &[
            &encode(s)?,
            &format!("{first} {last}"),
            &format!("{last} {first}"),
            &identifier,
            &compact(&identifier),
            &s.global_identifier
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_lowercase(),
            &french_sort_key(&format!("{} {}", s.first_name, s.last_name))?,
        ],
    )
}

fn bindings(q: &Query, a: &Visibility) -> String {
    json!({
        "words": words(&q.q),
        "compact": compact(&q.q.to_lowercase()),
        "class": q.class_group_id,
        "period": q.period_id,
        "view": q.view.is_some(),
        "status": q.status,
        "pending": q.photo_review.is_some(),
        "history": q.status.as_ref().is_some_and(|s| s != "active"),
        "year": a.year,
        "all": a.students.all,
        "ids": a.students.ids,
        "classes": a.students.classes,
        "parents": a.guardians.all,
        "parentIds": a.guardians.ids,
        "parentClasses": a.guardians.classes,
        "placements": records::year_grants(&a.enrollments),
        "attendance": records::year_grants(&a.attendance),
        "grades": records::year_grants(&a.grades),
        "labels": a.classes,
        "offset": q.offset.unwrap_or_default(),
        "limit": q.limit.unwrap_or(25)
    })
    .to_string()
}

// Keep the class lookup outside an OR so SQLite can seek students by roster ID.
fn matching(q: &Query) -> String {
    let class_filter = if q.class_group_id.is_some() {
        "AND s.id IN (SELECT student FROM roster)"
    } else {
        ""
    };
    let words = words(&q.q);
    let search_filter = if words.is_empty() {
        String::new()
    } else {
        let (keys, identifier) = if q.view.is_some() {
            ("name_key", "")
        } else {
            (
                "(name_key||' '||identifier_key||' '||global_key||' '||compact_key)",
                " OR (?1->>'$.compact'<>'' AND instr(compact_key,?1->>'$.compact'))",
            )
        };
        format!(
            "AND (NOT EXISTS(SELECT 1 FROM json_each(?1,'$.words') w WHERE instr({},w.value)=0){identifier})",
            plain(keys, &words)
        )
    };
    format!(
        include_str!("sql/matching_students.sql"),
        class_filter = class_filter,
        search_filter = search_filter
    )
}

const PAGE: &str = "LIMIT (?1->>'$.limit') OFFSET (?1->>'$.offset')";

impl<D: Sql> Directory for Store<D> {
    fn student_page(&self, q: &Query, a: &Visibility) -> Result<Page> {
        let dir = if q.sort_dir == Direction::Desc {
            "DESC"
        } else {
            "ASC"
        };
        // Only fixed, typed expressions can be interpolated. User values stay bound.
        let ordering = match q.sort {
            // A class is small enough to order without its accents. The whole
            // school pages through an index instead.
            Sort::Roster if q.class_group_id.is_some() => {
                format!("{},id", unaccented("reverse_key"))
            }
            Sort::Roster => "doc->>'$.lastName',doc->>'$.firstName',id".to_owned(),
            Sort::Name => format!("sort_key {dir},id"),
            Sort::Status => format!("doc->>'$.status' {dir},sort_key,id"),
            Sort::Average => format!("coalesce(average,0) {dir},sort_key,id"),
            Sort::Attendance => format!("coalesce(attendance,-1) {dir},sort_key,id"),
            Sort::Class => format!("label {dir},sort_key,id"),
        };
        // Student-only orders can skip placement and metric lookups for off-page rows.
        // Derived orders need those values for every match before applying the offset.
        let (early, late) = match q.sort {
            Sort::Roster | Sort::Name | Sort::Status => (format!("ORDER BY {ordering} {PAGE}"), ""),
            Sort::Average | Sort::Attendance | Sort::Class => (String::new(), PAGE),
        };
        let sql = matching(q)
            + &format!(
                include_str!("sql/student_directory.sql"),
                early = early,
                ordering = ordering,
                late = late
            );
        self.query(&sql, &[&bindings(q, a)])?
            .pop()
            .ok_or(Error::Storage)
    }
    fn class_members(&self, q: &Query, a: &Visibility) -> Result<Vec<StudentId>> {
        self.query(
            &(matching(q) + " SELECT json_quote(id) AS doc FROM matching ORDER BY id"),
            &[&bindings(q, a)],
        )
    }
}
