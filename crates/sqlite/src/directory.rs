use super::*;
use edaya_application::directory::{Directory, Visibility};
use edaya_domain::directory::*;
use serde_json::json;

// Compute the order once per edit. Filtering and pagination must agree about
// the order of an entire school, including names outside the requested page.
pub(super) fn class_row(class: &Class) -> Result<(&Class, String, String)> {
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

pub(super) fn write_student(db: &impl Sql, s: &Student, update: bool) -> Result<()> {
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
    let search = if q.view.is_some() { &q.q } else { q.q.trim() }.to_lowercase();
    json!({
        "search":search,"compact":compact(&search),"class":q.class_group_id,"period":q.period_id,"view":q.view.is_some(),
        "status":q.status,"pending":q.photo_review.is_some(),"history":q.status.as_ref().is_some_and(|s|s!="active"),
        "year":a.year,"all":a.students.all,"ids":a.students.ids,"classes":a.students.classes,
        "parents":a.guardians.all,"parentIds":a.guardians.ids,"parentClasses":a.guardians.classes,
        "placements":records::year_grants(&a.enrollments),
        "attendance":records::year_grants(&a.attendance),
        "grades":records::year_grants(&a.grades),"labels":a.classes,
        "offset":q.offset.unwrap_or_default(),"limit":q.limit.unwrap_or(25)
    }).to_string()
}
const MATCHING: &str = include_str!("matching_students.sql");
impl<D: Sql> Directory for Store<D> {
    fn student_page(&self, q: &Query, a: &Visibility) -> Result<Page> {
        let dir = if q.sort_dir == Direction::Desc {
            "DESC"
        } else {
            "ASC"
        };
        // Only fixed, typed expressions can be interpolated. User values stay bound.
        let ordering = match q.sort {
            Sort::Roster if q.class_group_id.is_some() => "id".to_owned(),
            Sort::Roster => "doc->>'$.lastName',doc->>'$.firstName',id".to_owned(),
            Sort::Name => format!("sort_key {dir},id"),
            Sort::Status => format!("doc->>'$.status' {dir},sort_key,id"),
            Sort::Average => format!("coalesce(average,0) {dir},sort_key,id"),
            Sort::Attendance => format!("coalesce(attendance,-1) {dir},sort_key,id"),
            Sort::Class => format!("label {dir},sort_key,id"),
        };
        let sql = format!(
            "{MATCHING}{}",
            include_str!("student_directory.sql").replace("/*order*/", &ordering)
        );
        self.query(&sql, &[&bindings(q, a)])?
            .pop()
            .ok_or(Error::Storage)
    }
    fn class_members(&self, q: &Query, a: &Visibility) -> Result<Vec<StudentId>> {
        self.query(
            &format!("{MATCHING} SELECT json_quote(id) AS doc FROM matching ORDER BY id"),
            &[&bindings(q, a)],
        )
    }
}
