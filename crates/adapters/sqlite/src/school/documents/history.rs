use crate::{Sql, Store};
use edaya_school::domain::{
    Result,
    documents::{Projection, Query},
};

/// Use only the selected predicates so a student or source filter can start
/// with an index seek. Values, including empty strings, always stay bound.
pub(super) fn list(repo: &Store<impl Sql>, q: &Query) -> Result<Vec<Projection>> {
    let filters = [
        (
            "doc->>'$.projection.studentId'",
            q.student_id.as_ref().map(|id| id.as_str()),
        ),
        (
            "doc->>'$.projection.academicYearId'",
            q.academic_year_id.as_ref().map(|id| id.as_str()),
        ),
        (
            "doc->>'$.projection.classGroupId'",
            q.class_group_id.as_ref().map(|id| id.as_str()),
        ),
        (
            "doc->>'$.projection.templateKey'",
            q.template_key.as_deref(),
        ),
        ("doc->>'$.projection.sourceId'", q.source_id.as_deref()),
        ("state", q.status.as_deref()),
    ];
    let mut sql = String::from("SELECT doc->'$.projection' AS doc FROM documents");
    let mut args = Vec::new();
    for (column, value) in filters {
        if let Some(value) = value {
            sql.push_str(if args.is_empty() { " WHERE " } else { " AND " });
            sql.push_str(column);
            sql.push_str(" = ?");
            args.push(value);
        }
    }
    sql.push_str(" ORDER BY rowid");
    repo.query(&sql, &args)
}
