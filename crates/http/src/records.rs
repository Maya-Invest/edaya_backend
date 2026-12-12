use super::*;
use edaya_application::{Session, records::*};

const INVALID: Error = Error::Invalid("Invalid record selection");
const COMMON: &[&str] = &["id", "status", "createdAt"];
const STUDENTS: &[&str] = &[
    "schoolId",
    "firstName",
    "lastName",
    "identifier",
    "globalIdentifier",
    "gender",
    "birthDate",
    "enrollmentDate",
    "subjectId",
    "photoAttachmentId",
    "sourceFullName",
    "nationality",
    "placeOfBirth",
];
const PLACEMENTS: &[&str] = &[
    "classGroupId",
    "studentId",
    "academicYearId",
    "enrolledAt",
    "endedAt",
    "endReason",
    "progressionDecision",
    "previousEnrollmentId",
    "closedBy",
];

fn field(name: &str, collection: Collection) -> Result<&'static str> {
    let additional: &[&str] = match collection {
        Collection::Invitations => &[
            "schoolId",
            "targetId",
            "kind",
            "deliveryStatus",
            "contactChannel",
            "createdByStaffId",
            "expiresAt",
            "lastSentAt",
            "acceptedAt",
            "acceptedSubjectId",
        ],
        Collection::Marks => &[
            "schoolId",
            "studentId",
            "sheetId",
            "justificationStatus",
            "createdBy",
            "correctedByStaffId",
            "correctedAt",
            "justifiedAt",
            "justifiedByStaffId",
            "updatedAt",
        ],
        Collection::Sheets => &[
            "schoolId",
            "classGroupId",
            "lessonSessionId",
            "date",
            "kind",
            "submittedBy",
            "submittedAt",
            "updatedAt",
        ],
        Collection::Students => STUDENTS,
        Collection::Enrollments => PLACEMENTS,
        Collection::Guardians => &[
            "schoolId",
            "firstName",
            "lastName",
            "identifier",
            "subjectId",
            "phone",
            "email",
            "hasAccess",
        ],
        Collection::Links => &[
            "schoolId",
            "guardianId",
            "studentId",
            "relationship",
            "isPrimary",
            "isBillingContact",
            "legalGuardian",
            "canPickup",
            "receivesAcademicReports",
            "receivesAttendanceAlerts",
        ],
    };
    COMMON
        .iter()
        .chain(additional)
        .copied()
        .find(|k| *k == name)
        .ok_or(INVALID)
}
fn negate(item: Condition, negate: bool) -> Condition {
    if negate {
        Condition::Not(Box::new(item))
    } else {
        item
    }
}
fn comparison(field: &'static str, key: &str, v: &Value) -> Result<Condition> {
    use Comparison::*;
    if key == "$exists" {
        return Ok(negate(
            Condition::Exists(field),
            !v.as_bool().ok_or(INVALID)?,
        ));
    }
    if matches!(key, "$in" | "$nin") {
        let list: Vec<String> = body(v.clone())?;
        return Ok(negate(Condition::In(field, list), key == "$nin"));
    }
    if v.is_null() && matches!(key, "$eq" | "$ne") {
        return Ok(negate(Condition::Exists(field), key == "$eq"));
    }
    if matches!(
        field,
        "hasAccess"
            | "isPrimary"
            | "isBillingContact"
            | "legalGuardian"
            | "canPickup"
            | "receivesAcademicReports"
            | "receivesAttendanceAlerts"
    ) {
        if !matches!(key, "$eq" | "$ne") {
            return Err(INVALID);
        }
        return Ok(negate(
            Condition::Flag(field, v.as_bool().ok_or(INVALID)?),
            key == "$ne",
        ));
    }
    let op = match key {
        "$eq" => Equal,
        "$ne" => NotEqual,
        "$lt" => Less,
        "$gt" => Greater,
        "$lte" => AtMost,
        "$gte" => AtLeast,
        _ => return Err(INVALID),
    };
    Ok(Condition::Compare(
        field,
        op,
        v.as_str().ok_or(INVALID)?.to_owned(),
    ))
}
fn filters(input: &Value, c: Collection, depth: usize, budget: &mut usize) -> Result<Condition> {
    if depth > 12 {
        return Err(INVALID);
    }
    *budget = budget.checked_sub(1).ok_or(INVALID)?;
    let mut terms = vec![];
    for (k, v) in input.as_object().ok_or(INVALID)? {
        match k.as_str() {
            "$offset" | "$limit" | "$orderBy" if depth == 0 => {}
            "$and" | "$or" => {
                let nested = v
                    .as_array()
                    .ok_or(INVALID)?
                    .iter()
                    .map(|part| filters(part, c, depth + 1, budget))
                    .collect::<Result<_>>()?;
                terms.push(if k == "$and" {
                    Condition::All(nested)
                } else {
                    Condition::Any(nested)
                })
            }
            "$not" => terms.push(negate(filters(v, c, depth + 1, budget)?, true)),
            key => {
                let f = field(key, c)?;
                if let Some(ops) = v.as_object() {
                    for (key, operand) in ops {
                        terms.push(comparison(f, key, operand)?);
                    }
                } else {
                    terms.push(comparison(f, "$eq", v)?)
                }
            }
        }
    }
    *budget = budget.checked_sub(terms.len()).ok_or(INVALID)?;
    Ok(Condition::All(terms))
}

pub fn read(
    repo: &impl Reader,
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
) -> Result<Value> {
    let (c, action) = if let Some(s) = path.strip_prefix("/core/entities/account-invitations/") {
        (Collection::Invitations, s)
    } else if let Some(s) = path.strip_prefix("/core/entities/guardians/") {
        (Collection::Guardians, s)
    } else if let Some(s) = path.strip_prefix("/core/entities/guardian-links/") {
        (Collection::Links, s)
    } else if let Some(s) = path.strip_prefix("/core/entities/students/") {
        (Collection::Students, s)
    } else if let Some(s) = path.strip_prefix("/core/entities/attendance-records/") {
        (Collection::Marks, s)
    } else if let Some(s) = path.strip_prefix("/core/entities/attendance-sheets/") {
        (Collection::Sheets, s)
    } else {
        (
            Collection::Enrollments,
            path.strip_prefix("/core/entities/enrollments/")
                .ok_or(Error::Missing)?,
        )
    };
    let (action, input) = match method {
        "GET" if !action.contains('/') && !action.is_empty() => {
            let id = percent_decode_str(action)
                .decode_utf8()
                .map_err(|_| INVALID)?;
            ("one", json!({"id":id}))
        }
        "POST" if matches!(action, "list" | "one" | "count") => (action, input),
        _ => return Err(Error::Missing),
    };
    let mut order = vec![];
    if let Some(orders) = input.get("$orderBy") {
        for item in orders.as_array().ok_or(INVALID)? {
            let desc = match item["direction"].as_str() {
                Some("asc") => false,
                Some("desc") => true,
                _ => return Err(INVALID),
            };
            order.push((field(item["field"].as_str().ok_or(INVALID)?, c)?, desc));
        }
    }
    let limit: u32 = input
        .get("$limit")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(50);
    if limit == 0 || order.len() > 16 {
        return Err(INVALID);
    }
    let query = Query {
        filter: filters(&input, c, 0, &mut 240)?,
        order,
        limit: if action == "one" { 1 } else { limit.min(500) },
        offset: input
            .get("$offset")
            .cloned()
            .map(body)
            .transpose()?
            .unwrap_or(0),
        count: action == "count",
    };
    let result = edaya_application::records::read(repo, &session.actor, c, query)?;
    let rows = match result {
        Records::Marks(items) => render(items)?,
        Records::Sheets(items) => render(items)?,
        Records::Invitations(items) => render(items)?,
        Records::Guardians(items) => render(items)?,
        Records::Links(items) => render(items)?,
        Records::Count(n) => return Ok(json!({"count":n})),
        Records::Students(s) => render(s)?,
        Records::Enrollments(e) => render(e)?,
    };
    if action == "one" {
        rows.get(0).cloned().ok_or(Error::Missing)
    } else {
        Ok(rows)
    }
}
