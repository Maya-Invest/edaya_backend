//! Fixed sources and year scopes shared by previews, access checks and exports.
use super::CHUNK;
use crate::{Sql, Store, common::encode};
use edaya_school::domain::{Error, Result, YearId, imports::ImportKind};
use serde_json::Value;
use std::collections::HashSet;

struct Source {
    table: &'static str,
    scope: Option<&'static str>,
}

impl Source {
    fn for_key(key: &str) -> Result<Self> {
        let annual = Some("year=?");
        let (table, scope) = match key {
            "students" => ("students", None),
            "guardians" => ("guardians", None),
            "teachers" => ("teachers", None),
            "staffMembers" => ("staff_members", None),
            "gradeLevels" => ("grade_levels", None),
            "guardianLinks" => ("guardian_links", None),
            "academicDisciplines" => ("academic_disciplines", None),
            "placementStatuses" => ("placement_statuses", None),
            "subjectCategories" => ("subject_categories", None),
            "classGroups" => ("classes", annual),
            "subjects" => ("subjects", annual),
            "teacherAssignments" => ("teacher_assignments", annual),
            "catalogServices" => ("fee_catalog", annual),
            "studentServiceEnrollments" => ("fee_enrollments", annual),
            "payments" => ("fee_payments", annual),
            "studentYearAccounts" => ("fee_accounts", annual),
            "studentCharges" => ("fee_charges", annual),
            "studentAcademicYearProfiles" => ("student_annual_profiles", annual),
            "teacherAcademicYearProfiles" => ("teacher_annual_profiles", annual),
            "enrollments" => (
                "enrollments",
                Some("json_extract(doc,'$.academicYearId')=?"),
            ),
            "classSubjects" => (
                "class_subjects",
                Some("class IN (SELECT id FROM classes WHERE year=?)"),
            ),
            "subjectMatters" => (
                "subject_matters",
                // Drop TEXT affinity on the subquery result so the JSON
                // expression can seek chapter_subject. IDs are strings.
                Some("doc->>'$.subjectId' IN (SELECT +id FROM subjects WHERE year=?)"),
            ),
            _ => return Err(Error::Forbidden),
        };
        Ok(Self { table, scope })
    }

    fn select<'a>(&self, columns: &str, year: &'a YearId) -> (String, Vec<&'a str>) {
        let mut sql = format!("SELECT {columns} FROM {} WHERE ", self.table);
        let mut args = vec![];
        if let Some(scope) = self.scope {
            sql.push_str(scope);
            sql.push_str(" AND ");
            args.push(year.as_str());
        }
        (sql, args)
    }
}

pub(super) fn list(
    repo: &Store<impl Sql>,
    key: &str,
    year: &YearId,
    after: Option<&str>,
    limit: Option<usize>,
) -> Result<Vec<Value>> {
    let (mut sql, mut args) = Source::for_key(key)?.select("doc", year);
    if let Some(cursor) = after {
        sql.push_str("id>?");
        args.push(cursor);
    } else {
        sql.push_str("true");
    }
    sql.push_str(" ORDER BY id");
    let size;
    if let Some(n) = limit {
        size = n.to_string();
        sql.push_str(" LIMIT ?");
        args.push(&size);
    }
    repo.query(&sql, &args)
}

pub(super) fn matching_people(
    repo: &Store<impl Sql>,
    kind: ImportKind,
    target: &str,
    identifier: &str,
) -> Result<Vec<Value>> {
    if !kind.human() {
        return Err(Error::Storage);
    }
    let table = Source::for_key(kind.name())?.table;
    repo.query(
        &format!("SELECT doc FROM {table} WHERE id=?1 OR doc->>'$.identifier'=?2"),
        &[target, identifier],
    )
}

pub(super) fn people(
    repo: &Store<impl Sql>,
    key: &str,
    year: &YearId,
    ids: &[&str],
) -> Result<Vec<Value>> {
    let column = match key {
        "studentAcademicYearProfiles" => "student",
        "teacherAcademicYearProfiles" => "teacher",
        // One active placement per requested student. Do not drive this
        // lookup from the year-wide index used for complete exports.
        "enrollments" => {
            return repo.query(
                "SELECT doc FROM enrollments WHERE status='active'
                AND student IN (SELECT value FROM json_each(?)) AND doc->>'$.academicYearId'=?",
                &[&encode(&ids)?, year.as_str()],
            );
        }
        _ => return Err(Error::Forbidden),
    };
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (mut sql, mut args) = Source::for_key(key)?.select("doc", year);
    sql.push_str(column);
    sql.push_str(" IN (SELECT value FROM json_each(?))");
    let input = encode(&ids)?;
    args.push(&input);
    repo.query(&sql, &args)
}

pub(super) fn targets(
    repo: &Store<impl Sql>,
    kind: ImportKind,
    year: &YearId,
    ids: &[&str],
) -> Result<HashSet<String>> {
    let (mut sql, args) = Source::for_key(kind.name())?.select("id AS doc", year);
    sql.push_str("id IN (SELECT value FROM json_each(?))");
    let mut found = HashSet::new();
    for group in ids.chunks(CHUNK) {
        let input = encode(&group)?;
        let mut params = args.clone();
        params.push(&input);
        found.extend(repo.0.documents(&sql, &params)?);
    }
    Ok(found)
}
