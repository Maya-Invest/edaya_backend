use super::*;

pub(super) fn day(v: &Value) -> &str {
    text(v).get(..10).unwrap_or_default()
}
pub(in crate::services::imports) fn annual(k: ImportKind) -> &'static [&'static str] {
    if k == Students {
        &["placementStatusId", "isRepeating"]
    } else {
        &[
            "disciplineIds",
            "declaredHours",
            "hoursPeriod",
            "hoursPeriodLabel",
        ]
    }
}
pub(in crate::services::imports) const REL: &[&str] = &[
    "relationship",
    "isPrimary",
    "isBillingContact",
    "legalGuardian",
    "canPickup",
    "emergencyContactPriority",
    "receivesAcademicReports",
    "receivesAttendanceAlerts",
    "contactRestrictions",
    "notes",
];
pub(in crate::services::imports) fn pick(v: &Value, keys: &[&str]) -> Value {
    let mut data = json!({});
    for key in keys {
        if let Some(cell) = v.get(*key) {
            data[*key] = cell.clone()
        }
    }
    data
}
pub(in crate::services::imports) fn project(k: ImportKind, orig: &Value) -> Value {
    let mut out = pick(orig, &["id", "schoolId", "academicYearId"]);
    for field in k
        .template()
        .columns
        .iter()
        .filter_map(|c| c.field.as_deref())
    {
        if k == Guardians && (REL.contains(&field) || field == "studentIds")
            || matches!(k, Students | Teachers) && annual(k).contains(&field)
        {
            continue;
        }
        if let Some(v) = orig.get(field) {
            out[field] = v.clone()
        }
    }
    out
}
pub(in crate::services::imports) fn remove(v: &mut Value, keys: &[&str]) {
    if let Some(obj) = v.as_object_mut() {
        for k in keys {
            obj.remove(*k);
        }
    }
}
pub(in crate::services::imports) fn instants(v: &mut Value) {
    for k in [
        "birthDate",
        "enrollmentDate",
        "enrolledAt",
        "startsAt",
        "endsAt",
        "paymentDate",
        "dueDate",
    ] {
        if let Some(s) = v[k].as_str()
            && s.len() == 10
        {
            v[k] = json!(format!("{s}T00:00:00.000Z"))
        }
    }
}
pub(in crate::services::imports) fn registration(k: ImportKind, v: &Value, r: &Row) -> Value {
    let mut q = project(k, v);
    remove(
        &mut q,
        &["academicYearId", "classGroupId", "enrolledAt", "status"],
    );
    q["requestId"] = json!(r.operation_id);
    if k == Guardians {
        q["hasAccess"] = json!(false)
    }
    if matches!(k, Staff | Guardians) {
        q["sendAccountInvitation"] = json!(false)
    }
    instants(&mut q);
    q
}
fn extend(v: &mut Value, other: Value) {
    if let Value::Object(map) = other {
        for (k, cell) in map {
            v[k] = cell
        }
    }
}
pub(super) fn link(school: &SchoolId, v: &Value, at: Instant) -> Result<Value> {
    let mut q = pick(v, REL);
    extend(&mut q, pick(v, &["id", "guardianId", "studentId"]));
    let cmd: crate::domain::people::family::LinkCommand = decode!(q);
    Ok(project(
        GuardianRelationships,
        &json!(cmd.resolve(school, None, true, at)?),
    ))
}
pub(super) fn construct(r: &Row, v: &mut Value, at: Instant) -> Result<()> {
    let k = r.kind;
    if k.named() {
        let name = text(&v["name"]);
        if name.trim().is_empty() {
            return Err(Error::Invalid("Name required"));
        }
        v["shortName"] = json!(crate::domain::academics::academic::short_name(
            name,
            v["shortName"].as_str()
        )?);
    }
    if k.human() {
        let q = registration(k, v, r);
        let normalized = match k {
            Students => {
                let data: RegisterStudent = decode!(q);
                json!(data.make(StudentId::new(&r.target_id)?, at)?)
            }
            Guardians => {
                let data: RegisterGuardian = decode!(q);
                json!(data.make(ActorId::new(&r.target_id)?, at)?)
            }
            Teachers => {
                let data: RegisterTeacher = decode!(q);
                json!(data.create(ActorId::new(&r.target_id)?, at)?)
            }
            Staff => {
                let data: Register = decode!(q);
                json!(data.create(ActorId::new(&r.target_id)?, at)?)
            }
            _ => return Err(Error::Storage),
        };
        extend(v, project(k, &normalized));
    }
    match k {
        AcademicDisciplines | PlacementStatuses => {
            if v["isActive"].is_null() {
                v["isActive"] = json!(true)
            }
        }
        Classes => {
            let _: crate::domain::academics::curriculum::CreateClass = decode!(project(k, v));
            if v["capacity"] == 0 {
                return Err(Error::Invalid("Invalid capacity"));
            }
            if v["attendanceMode"].is_null() {
                v["attendanceMode"] = json!("daily")
            }
        }
        Subjects => {
            let mut data = project(k, v);
            remove(&mut data, &["schoolId"]);
            let q: crate::domain::academics::curriculum::SubjectInput = decode!(data);
            extend(v, project(k, &json!(q.prepare(&r.school_id, None, at)?)));
        }
        GuardianRelationships => extend(v, link(&r.school_id, v, at)?),
        Chapters if blank(&v["subjectId"]) || v["sequenceOrder"].as_u64().is_none() => {
            return Err(Error::Invalid("Invalid chapter"));
        }
        TeacherAssignments if blank(&v["teacherId"]) || blank(&v["classGroupId"]) => {
            return Err(Error::Invalid("Invalid assignment"));
        }
        _ => {}
    }
    Ok(())
}
