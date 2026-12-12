//! Filtering for bounded, tenant-local reference catalogs after authorization.
//! High-volume resources apply scope and pagination in storage.
use super::*;
use edaya_application::staff;
use edaya_application::teaching::{self, TeachingReads};
use edaya_application::{Session, family};
use std::cmp::Ordering;

const BAD: Error = Error::Invalid("Invalid entity query");

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Asc,
    Desc,
}
#[derive(Deserialize)]
struct Order {
    field: String,
    direction: Direction,
}

fn condition(field: &str, query: &Value) -> Result<bool> {
    if let Some(s) = query.as_str() {
        return Ok(field == s);
    }
    let ops = query.as_object().ok_or(BAD)?;
    let mut pass = true;
    for (op, value) in ops {
        let text = || value.as_str().ok_or(BAD);
        pass &= match op.as_str() {
            "$eq" => field == text()?,
            "$ne" => field != text()?,
            "$exists" => value.as_bool().ok_or(BAD)?,
            "$lt" => field < text()?,
            "$gt" => field > text()?,
            "$gte" => field >= text()?,
            "$lte" => field <= text()?,
            "$in" | "$nin" => {
                let mut found = false;
                for item in value.as_array().ok_or(BAD)? {
                    found |= item.as_str().ok_or(BAD)? == field;
                }
                found == (op == "$in")
            }
            _ => return Err(BAD),
        };
    }
    Ok(pass)
}

fn matches(row: &Value, input: &Value, fields: &[&str], nested: bool) -> Result<bool> {
    let mut pass = true;
    for (key, query) in input.as_object().ok_or(BAD)? {
        pass &= match key.as_str() {
            "$orderBy" | "$offset" | "$limit" if !nested => true,
            "$not" => !matches(row, query, fields, true)?,
            "$and" | "$or" => {
                let is_and = key == "$and";
                let mut result = is_and;
                for term in query.as_array().ok_or(BAD)? {
                    let yes = matches(row, term, fields, true)?;
                    if is_and { result &= yes } else { result |= yes }
                }
                result
            }
            field if fields.contains(&field) => match &row[field] {
                Value::String(s) => condition(s, query)?,
                Value::Bool(v) => match query {
                    Value::Bool(b) => v == b,
                    Value::Object(o) if o.len() == 1 && o.contains_key("$eq") => {
                        *v == o["$eq"].as_bool().ok_or(BAD)?
                    }
                    _ => return Err(BAD),
                },
                Value::Null => query.is_null() || query.get("$exists") == Some(&Value::Bool(false)),
                _ => return Err(BAD),
            },
            _ => return Err(BAD),
        };
    }
    Ok(pass)
}

fn list(rows: Vec<Value>, action: &str, input: Value, fields: &[&str]) -> Result<Value> {
    let orders: Vec<Order> = input
        .get("$orderBy")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or_default();
    if orders.iter().any(|o| !fields.contains(&o.field.as_str())) {
        return Err(BAD);
    }
    let mut results = vec![];
    for item in rows {
        if matches(&item, &input, fields, false)? {
            results.push(item)
        }
    }
    if action == "count" {
        return Ok(json!({"count":results.len()}));
    }
    if !orders.is_empty() {
        results.sort_by(|a, b| {
            for order in &orders {
                let cmp = a[&order.field].as_str().cmp(&b[&order.field].as_str());
                if cmp != Ordering::Equal {
                    return match order.direction {
                        Direction::Asc => cmp,
                        Direction::Desc => cmp.reverse(),
                    };
                }
            }
            Ordering::Equal
        })
    }
    let offset: usize = input
        .get("$offset")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(0);
    let limit: usize = input
        .get("$limit")
        .cloned()
        .map(body)
        .transpose()?
        .unwrap_or(50);
    if limit == 0 {
        return Err(BAD);
    }
    let mut page = results.into_iter().skip(offset).take(limit.min(500));
    match action {
        "one" => page.next().ok_or(Error::Missing),
        "list" => Ok(Value::Array(page.collect())),
        _ => Err(Error::Missing),
    }
}

pub fn read(
    repo: &(
         impl edaya_application::calendar::Calendar
         + edaya_application::delivery::Deliveries
         + edaya_application::documents::Documents
     ),
    session: &Session,
    method: &str,
    path: &str,
    input: Value,
) -> Result<Value> {
    let (resource, action) = path
        .strip_prefix("/core/entities/")
        .and_then(|p| p.split_once('/'))
        .ok_or(Error::Missing)?;
    if action.is_empty() || action.contains('/') {
        return Err(Error::Missing);
    }
    let (rows, fields): (Vec<Value>, &[&str]) = match resource {
        "document-issuances" => (
            // Use the same actor- and template-filtered projection as the
            // history query. Never return the stored render packet or key.
            rows(edaya_application::documents::list(
                repo,
                session,
                body(json!({}))?,
            )?)?,
            &[
                "id",
                "templateKey",
                "templateVersion",
                "locale",
                "academicYearId",
                "sourceType",
                "sourceId",
                "studentId",
                "classGroupId",
                "number",
                "status",
                "createdAt",
            ],
        ),
        "message-deliveries" => (
            rows(edaya_application::delivery::messages(repo, &session.actor)?)?,
            &[
                "id",
                "subjectId",
                "recipientId",
                "recipientKind",
                "eventKey",
                "sourceKey",
                "announcementId",
                "schoolId",
                "status",
                "createdAt",
                "sentAt",
                "readAt",
                "updatedAt",
            ],
        ),
        "lesson-sessions" => (
            rows(edaya_application::calendar::lessons(repo, session)?)?,
            &[
                "id",
                "schoolId",
                "classGroupId",
                "classSubjectId",
                "scheduleId",
                "startsAt",
                "endsAt",
                "displayLabel",
                "status",
                "timetableGenerated",
                "isException",
                "createdAt",
            ],
        ),
        "teachers" => (
            rows(teaching::teachers(repo, session)?)?,
            &[
                "id",
                "schoolId",
                "firstName",
                "lastName",
                "email",
                "phone",
                "identifier",
                "subjectId",
                "isActive",
                "createdAt",
            ],
        ),
        "teacher-assignments" => (
            teacher_assignments(repo, teaching::assignments(repo, session)?)?,
            &[
                "id",
                "teacherId",
                "academicYearId",
                "kind",
                "status",
                "classGroupId",
                "classSubjectId",
                "startsAt",
                "endsAt",
                "createdAt",
            ],
        ),
        "class-subjects" => (
            rows(teaching::catalog_program(repo, session)?.offerings)?,
            &["id", "subjectId", "classGroupId", "isOffered", "createdAt"],
        ),
        "subjects" => (
            rows(teaching::catalog_program(repo, session)?.subjects)?,
            &[
                "id",
                "schoolId",
                "gradeLevelId",
                "academicYearId",
                "isOptional",
                "name",
                "shortName",
                "categoryId",
                "disciplineId",
                "reportModuleId",
                "createdAt",
            ],
        ),
        "staff-members" if method == "GET" => {
            let id = percent_decode_str(action).decode_utf8().map_err(|_| BAD)?;
            return render(shell::member(repo, &session.actor, &ActorId::new(&id)?)?);
        }
        "staff-members" => (
            rows(staff::members(repo, &session.actor)?)?,
            &[
                "id",
                "schoolId",
                "firstName",
                "lastName",
                "email",
                "phone",
                "identifier",
                "subjectId",
                "accountKind",
                "isActive",
                "profileRole",
                "createdAt",
            ],
        ),
        "staff-assignments" => (
            rows(staff::assignments(repo, &session.actor)?)?,
            &[
                "id",
                "staffId",
                "academicYearId",
                "responsibility",
                "classGroupId",
                "classSubjectId",
                "lessonSessionId",
                "assessmentId",
                "createdAt",
            ],
        ),
        "academic-periods" => (
            rows(shell::periods(repo, &session.actor)?)?,
            &[
                "id",
                "schoolId",
                "name",
                "academicYearId",
                "type",
                "isPublished",
                "startDate",
                "endDate",
                "createdAt",
                "shortName",
            ],
        ),
        "period-definitions" => (
            rows(shell::definitions(repo, &session.actor)?)?,
            &[
                "id",
                "schoolId",
                "name",
                "academicYearId",
                "dayOfWeek",
                "isBreak",
                "isTeachingSlot",
                "startTime",
                "endTime",
                "createdAt",
                "shortName",
            ],
        ),
        "grade-levels" => (
            rows(shell::grades(repo, &session.actor)?)?,
            &["id", "schoolId", "name"],
        ),
        "class-groups" if method == "GET" && session.actor.profile().kind == Kind::Guardian => (
            classes(family::enrolled_classes(repo, &session.actor)?)?,
            &[],
        ),
        "class-groups" => (
            classes(shell::classes(repo, &session.actor)?)?,
            &[
                "homeroomStaffId",
                "id",
                "schoolId",
                "name",
                "academicYearId",
                "gradeLevelId",
                "attendanceMode",
            ],
        ),
        "schools" => (
            vec![render(family::school(repo, &session.actor)?)?],
            &["id", "name"],
        ),
        "academic-years" => (
            family::years(repo, &session.actor)?
                .into_iter()
                .map(render)
                .collect::<Result<_>>()?,
            &[
                "id",
                "schoolId",
                "name",
                "status",
                "shortName",
                "startDate",
                "endDate",
                "createdAt",
            ],
        ),
        _ => return Err(Error::Missing),
    };
    self::resource(rows, method, action, input, fields)
}
// Subject assignments store only the offering. Include its owning class on
// the wire without turning it into a homeroom grant in the stored record.
pub(super) fn teacher_assignments(
    repo: &impl TeachingReads,
    items: Vec<edaya_domain::teaching::Assignment>,
) -> Result<Vec<Value>> {
    use edaya_domain::teaching::Teaching;
    let offerings = items
        .iter()
        .filter_map(|a| match &a.teaching {
            Teaching::Subject { class_subject_id } => Some(class_subject_id.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if offerings.is_empty() {
        return rows(items);
    }
    let classes = repo
        .teacher_offerings(&offerings)?
        .into_iter()
        .map(|o| (o.offering, (o.year, o.class)))
        .collect::<std::collections::HashMap<_, _>>();
    items
        .iter()
        .map(|a| {
            let mut row = render(a)?;
            if let Teaching::Subject { class_subject_id } = &a.teaching
                && let Some((year, class)) = classes.get(class_subject_id)
                && year == &a.academic_year_id
            {
                row["classGroupId"] = json!(class);
            }
            Ok(row)
        })
        .collect()
}
pub(super) fn resource(
    rows: Vec<Value>,
    method: &str,
    action: &str,
    input: Value,
    fields: &[&str],
) -> Result<Value> {
    if action.is_empty() || action.contains('/') {
        return Err(Error::Missing);
    }
    match method {
        "GET" => {
            let id = percent_decode_str(action).decode_utf8().map_err(|_| BAD)?;
            rows.into_iter()
                .find(|row| row["id"] == id.as_ref())
                .ok_or(Error::Missing)
        }
        "POST" if matches!(action, "list" | "one" | "count") => list(rows, action, input, fields),
        _ => Err(Error::Missing),
    }
}
pub(super) fn rows<T: Serialize>(items: Vec<T>) -> Result<Vec<Value>> {
    items.into_iter().map(render).collect()
}
pub(crate) fn classes(items: Vec<Class>) -> Result<Vec<Value>> {
    let mut items = rows(items)?;
    for item in &mut items {
        item.as_object_mut()
            .ok_or(Error::Storage)?
            .remove("gradeOrder");
    }
    Ok(items)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchoolQuery {
    pub school_id: SchoolId,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CountsQuery {
    pub school_id: SchoolId,
    #[serde(default)]
    pub class_group_ids: Vec<ClassId>,
}
pub fn counts(c: shell::Counts) -> Value {
    json!({"schoolId":c.school_id,"activeEnrollmentCountsByClass":c.active,
        "studentCount":c.population.students,"guardianCount":c.population.guardians,
        "teacherCount":c.population.teachers,"staffCount":c.population.staff})
}
pub fn supplement(s: shell::Supplement) -> Result<Value> {
    Ok(
        json!({"grades":s.grades,"definitions":s.definitions,"classes":classes(s.classes)?,"counts":counts(s.counts)}),
    )
}
pub fn assignments(
    repo: &(impl StaffCatalog + TeachingReads),
    session: &Session,
    input: Value,
) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Request {
        academic_year_id: YearId,
    }
    let q: Request = body(input)?;
    let catalog = teaching::catalog(repo, session, &q.academic_year_id)?;
    let mut assignments = render(catalog.assignments)?;
    for row in assignments.as_array_mut().ok_or(Error::Storage)? {
        row.as_object_mut().ok_or(Error::Storage)?.retain(|k, _| {
            matches!(
                k.as_str(),
                "id" | "status"
                    | "kind"
                    | "startsAt"
                    | "endsAt"
                    | "classGroupId"
                    | "classSubjectId"
            )
        });
    }
    Ok(json!({
        "assignments":assignments,
        "classes":catalog.classes.iter().map(|c|json!({"id":c.id,"name":c.name,"attendanceMode":c.attendance_mode})).collect::<Vec<_>>(),
        "classSubjects":catalog.program.offerings.iter().map(|c|json!({"id":c.id,"subjectId":c.subject_id,"classGroupId":c.class_group_id})).collect::<Vec<_>>(),
        "subjects":catalog.program.subjects.iter().map(|s|json!({"id":s.id,"name":s.name})).collect::<Vec<_>>(),
    }))
}
