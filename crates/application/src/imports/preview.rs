use super::*;
use edaya_domain::imports::ImportKind::*;
use edaya_domain::{StudentId, people::*, staff::Register, teaching::RegisterTeacher};
use std::collections::{BTreeMap, BTreeSet};
type Check<T> = std::result::Result<T, Issue>;
type Records = BTreeMap<String, Value>;
type Index = HashMap<String, BTreeSet<String>>;

pub(super) struct Facts<'a, R> {
    repo: &'a R,
    b: &'a Batch,
    records: HashMap<String, Records>,
    by_field: HashMap<(String, String), Index>,
    staged: HashMap<(String, String), String>,
}
fn normalized_key(field: &str, v: &Value) -> String {
    let s = text(v);
    match field {
        "id" => s.to_owned(),
        "identifier" => s.trim().to_ascii_uppercase(),
        _ => reference_text(s),
    }
}
impl<'a, R: Imports> Facts<'a, R> {
    pub(super) fn new(repo: &'a R, b: &'a Batch) -> Self {
        Self {
            repo,
            b,
            records: HashMap::new(),
            by_field: HashMap::new(),
            staged: HashMap::new(),
        }
    }
    pub(super) fn all(&mut self, k: &str) -> Result<&Records> {
        if !self.records.contains_key(k) {
            let values = self.repo.import_records(k, &self.b.academic_year_id)?;
            self.records.insert(
                k.into(),
                values
                    .into_iter()
                    .map(|v| (text(&v["id"]).to_string(), v))
                    .collect(),
            );
        }
        self.records.get(k).ok_or(Error::Storage)
    }
    pub(super) fn get(&mut self, k: &str, id: &str) -> Result<Option<Value>> {
        Ok(self.all(k)?.get(id).cloned())
    }
    fn matching(&mut self, k: &str, field: &str, s: &str) -> Result<BTreeSet<String>> {
        if field == "id" {
            return Ok(if self.all(k)?.contains_key(s) {
                BTreeSet::from([s.to_string()])
            } else {
                BTreeSet::new()
            });
        }
        let key = (k.to_owned(), field.to_owned());
        if !self.by_field.contains_key(&key) {
            let mut idx = Index::new();
            for (id, v) in self.all(k)? {
                if !blank(&v[field]) {
                    idx.entry(normalized_key(field, &v[field]))
                        .or_default()
                        .insert(id.clone());
                }
            }
            self.by_field.insert(key.clone(), idx);
        }
        Ok(self.by_field[&key].get(s).cloned().unwrap_or_default())
    }
    fn stage(&mut self, r: &Row) -> Result<()> {
        let Some(v) = &r.proposed else { return Ok(()) };
        let key = r.kind.name();
        let old = self.all(key)?.get(&r.target_id).cloned();
        for ((kind, field), index) in &mut self.by_field {
            if kind != key {
                continue;
            }
            if let Some(w) = &old
                && let Some(set) = index.get_mut(&normalized_key(field, &w[field]))
            {
                set.remove(&r.target_id);
            }
            if !blank(&v[field]) {
                index
                    .entry(normalized_key(field, &v[field]))
                    .or_default()
                    .insert(r.target_id.clone());
            }
        }
        self.records
            .get_mut(key)
            .ok_or(Error::Storage)?
            .insert(r.target_id.clone(), v.clone());
        self.staged
            .insert((key.into(), r.target_id.clone()), r.id.clone());
        Ok(())
    }
    fn resolve(
        &mut self,
        a: &Actor,
        r: &mut Row,
        k: &str,
        assertions: Vec<Value>,
        grade: &str,
    ) -> Check<String> {
        auth::read(a, k)?;
        let parent = if grade.is_empty() {
            json!({})
        } else {
            json!({"gradeLevelId":grade})
        };
        let field = json!([k, assertions, parent]).to_string();
        if k == "subjects" && grade.is_empty() && !assertions.iter().any(|v| v["field"] == "id") {
            return Err(Issue::error("IMPORT_REFERENCE_SCOPE_REQUIRED"));
        }
        let mut found: Option<BTreeSet<String>> = None;
        for condition in assertions {
            let key = text(&condition["field"]);
            let matches = self.matching(k, key, &normalized_key(key, &condition["value"]))?;
            let matches = matches
                .into_iter()
                .filter(|id| grade.is_empty() || self.records[k][id]["gradeLevelId"] == grade)
                .collect::<BTreeSet<_>>();
            if matches.is_empty() {
                return Err(Issue::error("IMPORT_REFERENCE_UNRESOLVED").at(&field));
            }
            if let Some(before) = found.as_mut() {
                before.retain(|id| matches.contains(id))
            } else {
                found = Some(matches)
            }
        }
        let found = found.unwrap_or_default();
        let id = if found.is_empty() {
            return Err(Issue::error("IMPORT_REFERENCE_CONFLICTING").at(&field));
        } else if let Some(selected) = r.reference_selections.as_ref().and_then(|m| m.get(&field)) {
            if !found.contains(selected) {
                return Err(Issue::error("IMPORT_REFERENCE_UNRESOLVED").at(&field));
            }
            selected.clone()
        } else if found.len() > 1 {
            return Err(Issue::error("IMPORT_REFERENCE_AMBIGUOUS")
                .at(&field)
                .choices(found.into_iter().collect()));
        } else {
            found.into_iter().next().ok_or(Error::Storage)?
        };
        if let Some(dep) = self.staged.get(&(k.into(), id.clone()))
            && !r.dependencies.contains(dep)
        {
            r.dependencies.push(dep.clone())
        }
        r.resolved_references
            .get_or_insert_default()
            .insert(field, id.clone());
        Ok(id)
    }
    fn references(&mut self, a: &Actor, r: &mut Row, v: &mut Value) -> Check<()> {
        for (field, key) in [
            ("gradeLevelId", "gradeLevels"),
            ("classGroupId", "classGroups"),
            ("studentId", "students"),
            ("guardianId", "guardians"),
            ("teacherId", "teachers"),
            ("disciplineId", "academicDisciplines"),
            ("placementStatusId", "placementStatuses"),
            ("categoryId", "subjectCategories"),
            ("catalogServiceId", "catalogServices"),
            ("subjectId", "subjects"),
        ] {
            let mut assertions = vec![];
            for (suffix, kind) in [
                ("", "id"),
                ("Identifier", "identifier"),
                ("Name", "name"),
                ("ShortName", "shortName"),
            ] {
                let name = format!("{field}{suffix}");
                if !blank(&v[&name]) {
                    assertions.push(json!({"field":kind,"value":v[&name]}))
                }
                if !suffix.is_empty() {
                    v.as_object_mut().ok_or(Error::Storage)?.remove(&name);
                }
            }
            if assertions.is_empty() {
                continue;
            }
            let mut grade = String::new();
            if key == "subjects" {
                grade = text(&v["gradeLevelId"]).into();
                if let Some(class) = v["classGroupId"].as_str()
                    && let Some(group) = self.get("classGroups", class)?
                {
                    grade = text(&group["gradeLevelId"]).into()
                }
            }
            let id = self.resolve(a, r, key, assertions, &grade)?;
            if matches!(key, "academicDisciplines" | "placementStatuses")
                && self.records[key][&id]["isActive"] == false
            {
                return Err(Issue::error("IMPORT_INACTIVE_REFERENCE"));
            }
            v[field] = json!(id);
        }
        for (target, key, fields) in [
            (
                "studentIds",
                "students",
                &[("studentIds", "id"), ("studentIdentifiers", "identifier")][..],
            ),
            (
                "disciplineIds",
                "academicDisciplines",
                &[
                    ("disciplineIds", "id"),
                    ("disciplineNames", "name"),
                    ("disciplineShortNames", "shortName"),
                ][..],
            ),
        ] {
            let mut combined = None;
            for &(field, kind) in fields {
                let mut ids = BTreeSet::new();
                if !blank(&v[field]) {
                    for item in text(&v[field])
                        .split([';', '&'])
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let id =
                            self.resolve(a, r, key, vec![json!({"field":kind,"value":item})], "")?;
                        if key == "academicDisciplines"
                            && self.records[key][&id]["isActive"] == false
                        {
                            return Err(Issue::error("IMPORT_INACTIVE_REFERENCE"));
                        }
                        ids.insert(id);
                    }
                    if combined.as_ref().is_some_and(|prev| prev != &ids) {
                        return Err(Issue::error("IMPORT_REFERENCE_CONFLICTING"));
                    }
                    combined = Some(ids);
                }
                if field != target {
                    v.as_object_mut().ok_or(Error::Storage)?.remove(field);
                }
            }
            if let Some(ids) = combined {
                v[target] = json!(ids)
            }
        }
        Ok(())
    }
    pub(super) fn projected(&mut self, k: ImportKind, orig: &Value) -> Result<Value> {
        let mut v = project(k, orig);
        let id = text(&v["id"]);
        let person = if k == Students {
            "studentId"
        } else {
            "teacherId"
        };
        if matches!(k, Students | Teachers) {
            let key = if k == Students {
                "studentAcademicYearProfiles"
            } else {
                "teacherAcademicYearProfiles"
            };
            if let Some(profile) = self.all(key)?.values().find(|w| w[person] == id).cloned() {
                for &field in annual(k) {
                    v[field] = profile[field].clone()
                }
            }
            if k == Students
                && let Some(enrollment) = self
                    .all("enrollments")?
                    .values()
                    .find(|e| e["studentId"] == v["id"] && e["status"] == "active")
            {
                v["enrollmentId"] = enrollment["id"].clone();
                v["classGroupId"] = enrollment["classGroupId"].clone();
                v["enrolledAt"] = json!(day(&enrollment["enrolledAt"]));
            }
        }
        if k == Payments {
            v["amount"] = orig["amount"]
                .get("amount")
                .unwrap_or(&orig["amount"])
                .clone();
            v["paymentDate"] = json!(day(&orig["paymentDate"]));
            v["studentId"] = self
                .get("studentYearAccounts", text(&orig["accountId"]))?
                .ok_or(violation("IMPORT_TARGET_RESTRICTED_OR_MISSING"))?["studentId"]
                .clone();
        }
        if k == Billing {
            v["acceptedTerms"] = orig["acceptedTerms"].clone()
        }
        if k == TeacherAssignments
            && let Some(o) = self.get("classSubjects", text(&orig["classSubjectId"]))?
        {
            v["classGroupId"] = o["classGroupId"].clone();
            v["subjectId"] = o["subjectId"].clone();
        }
        if k == Chapters
            && let Some(s) = self.get("subjects", text(&orig["subjectId"]))?
        {
            v["gradeLevelId"] = s["gradeLevelId"].clone()
        }
        Ok(v)
    }
}
fn day(v: &Value) -> &str {
    text(v).get(..10).unwrap_or_default()
}
pub(super) fn annual(k: ImportKind) -> &'static [&'static str] {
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
pub(super) const REL: &[&str] = &[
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
pub(super) fn pick(v: &Value, keys: &[&str]) -> Value {
    let mut data = json!({});
    for key in keys {
        if let Some(cell) = v.get(*key) {
            data[*key] = cell.clone()
        }
    }
    data
}
pub(super) fn project(k: ImportKind, orig: &Value) -> Value {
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
pub(super) fn remove(v: &mut Value, keys: &[&str]) {
    if let Some(obj) = v.as_object_mut() {
        for k in keys {
            obj.remove(*k);
        }
    }
}
pub(super) fn instants(v: &mut Value) {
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
pub(super) fn registration(k: ImportKind, v: &Value, r: &Row) -> Value {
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
fn link(school: &SchoolId, v: &Value, at: Instant) -> Result<Value> {
    let mut q = pick(v, REL);
    extend(&mut q, pick(v, &["id", "guardianId", "studentId"]));
    let cmd: edaya_domain::family::LinkCommand = decode!(q);
    Ok(project(
        GuardianRelationships,
        &json!(cmd.resolve(school, None, true, at)?),
    ))
}
fn construct(r: &Row, v: &mut Value, at: Instant) -> Result<()> {
    let k = r.kind;
    if k.named() {
        let name = text(&v["name"]);
        if name.trim().is_empty() {
            return Err(Error::Invalid("Name required"));
        }
        v["shortName"] = json!(edaya_domain::academic::short_name(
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
            let _: edaya_domain::curriculum::CreateClass = decode!(project(k, v));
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
            let q: edaya_domain::curriculum::SubjectInput = decode!(data);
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
impl<R: Imports> Facts<'_, R> {
    fn find(&mut self, r: &Row, data: &Value) -> Check<Option<Value>> {
        let k = r.kind;
        let explicit = text(&r.values["target_id"]);
        if !explicit.is_empty() {
            return self
                .get(k.name(), explicit)?
                .map(Some)
                .ok_or(Issue::error("IMPORT_TARGET_RESTRICTED_OR_MISSING"));
        }
        if let Some(current) = self.get(k.name(), &r.target_id)? {
            return Ok(Some(current));
        }
        if k.named() {
            return Ok(None);
        }
        let fields = k.business_key();
        let ids = self.matching(
            k.name(),
            fields[0],
            &normalized_key(fields[0], &data[fields[0]]),
        )?;
        let mut candidates = ids
            .iter()
            .filter_map(|id| self.records[k.name()].get(id))
            .filter(|v| {
                if k == TeacherAssignments {
                    return v["kind"] == data["kind"]
                        && (if data["kind"] == "homeroom" {
                            v["classGroupId"] == data["classGroupId"]
                        } else {
                            v["classSubjectId"] == data["classSubjectId"]
                        });
                }
                (k != Billing || v["status"] == "active")
                    && fields[1..]
                        .iter()
                        .all(|f| !blank(&data[*f]) && v[*f] == data[*f])
            });
        let candidate = candidates.next().cloned();
        if candidates.next().is_some() {
            return Err(Issue::error("IMPORT_MATCH_AMBIGUOUS"));
        }
        Ok(candidate)
    }
    pub(super) fn prepare(&mut self, a: &Actor, r: &mut Row, at: Instant) -> Check<()> {
        let k = r.kind;
        auth::write(a, k)?;
        let mut data = normalized(k, &r.values, at)?;
        r.input_digest = self.repo.fingerprint(&json!([
            k,
            data,
            r.source_key,
            r.effective_mode,
            self.b.academic_year_id,
            self.b.enrollment_effective_date
        ]))?;
        if let Some(birth) = data["birthDate"]
            .as_str()
            .and_then(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        {
            let age = (at.date_naive() - birth).num_days() as f64 / 365.2425;
            if !(3.0..=80.0).contains(&age) {
                let mut issue = Issue::error("IMPORT_BIRTH_DATE_REVIEW").at("birth_date");
                issue.severity = "warning".into();
                r.issues.push(issue)
            }
        }
        self.references(a, r, &mut data)?;
        if k == TeacherAssignments && data["kind"] != "homeroom" {
            let offering = self.all("classSubjects")?.values().find(|v| {
                v["classGroupId"] == data["classGroupId"] && v["subjectId"] == data["subjectId"]
            });
            data["classSubjectId"] = if let Some(o) = offering {
                o["id"].clone()
            } else if r.dependencies.is_empty() {
                return Err(Issue::error("IMPORT_OFFERING_NOT_FOUND"));
            } else {
                json!(format!(
                    "pending:{}:{}",
                    text(&data["classGroupId"]),
                    text(&data["subjectId"])
                ))
            };
            data["kind"] = json!("subject");
        }
        let existing = self.find(r, &data)?;
        let mut current = None;
        if let Some(orig) = existing {
            if k == Staff && orig.get("accountKind").is_some_and(|s| s != "human") {
                return Err(Issue::error("IMPORT_HUMAN_STAFF_REQUIRED"));
            }
            if k.human()
                && !blank(&data["identifier"])
                && normalized_key("identifier", &orig["identifier"])
                    != normalized_key("identifier", &data["identifier"])
            {
                return Err(Issue::error("IMPORT_IDENTIFIER_IMMUTABLE"));
            }
            r.target_id = text(&orig["id"]).to_owned();
            current = Some(self.projected(k, &orig)?);
        }
        if self
            .repo
            .import_identity(k, &r.source_key)?
            .is_some_and(|i| i.bound && i.target_id != r.target_id)
        {
            return Err(Issue::error("IMPORT_IDENTITY_CONFLICT"));
        }
        let mode = if current.is_none() {
            Mode::M
        } else {
            r.effective_mode
        };
        let base=current.clone().unwrap_or_else(||json!({"id":r.target_id,"schoolId":self.b.school_id,"academicYearId":self.b.academic_year_id}));
        let mut v = merge(k, base.clone(), &data, mode)?;
        if matches!(k, Students | Teachers) && annual(k).iter().any(|f| data.get(*f).is_some()) {
            for &field in annual(k) {
                if v.get(field).is_none() {
                    v[field] = Value::Null
                }
            }
            if k == Teachers {
                if v["hoursPeriod"].is_null() {
                    v["hoursPeriod"] = json!("unspecified")
                }
                let mut ids = if mode == Mode::O {
                    vec![]
                } else {
                    base["disciplineIds"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                };
                for id in v["disciplineIds"].as_array().into_iter().flatten() {
                    if !ids.contains(id) {
                        ids.push(id.clone())
                    }
                }
                v["disciplineIds"] = json!(ids);
            }
        }
        match k {
            Students => {
                if !blank(&v["classGroupId"]) && base["classGroupId"] != v["classGroupId"] {
                    if blank(&data["enrolledAt"]) {
                        v["enrolledAt"] = json!(self.b.enrollment_effective_date)
                    }
                    if blank(&v["enrolledAt"]) {
                        return Err(Issue::error("IMPORT_ENROLLMENT_DATE_REQUIRED"));
                    }
                }
                if blank(&v["classGroupId"]) && !blank(&base["classGroupId"]) {
                    return Err(Issue::error("IMPORT_ENROLLMENT_CLOSE_WORKFLOW_REQUIRED"));
                }
            }
            Guardians => {
                if v["firstName"].is_null() {
                    v["firstName"] = json!("")
                }
                if let Some(ids) = data["studentIds"].as_array() {
                    let mut before = vec![];
                    let mut after = vec![];
                    for student in ids {
                        let old = self
                            .all("guardianLinks")?
                            .values()
                            .find(|l| l["guardianId"] == r.target_id && l["studentId"] == *student)
                            .map(|l| project(GuardianRelationships, l));
                        if let Some(old) = &old {
                            before.push(old.clone())
                        }
                        if mode == Mode::S {
                            continue;
                        }
                        let rel=old.unwrap_or_else(||json!({"id":format!("{}:{}",r.id,text(student)),"schoolId":self.b.school_id,"studentId":student,"guardianId":r.target_id}));
                        let rel = merge(GuardianRelationships, rel, &pick(&data, REL), mode)?;
                        after.push(link(&self.b.school_id, &rel, at)?);
                    }
                    if let Some(cur) = &mut current {
                        cur["studentRelationships"] = json!(before)
                    }
                    v["studentRelationships"] = if mode == Mode::S {
                        json!(before)
                    } else {
                        json!(after)
                    };
                }
            }
            ClassOfferings => {
                if current.is_none() && r.dependencies.is_empty() {
                    return Err(Issue::error("IMPORT_OFFERING_NOT_FOUND"));
                }
                if !v["isOffered"].is_boolean() {
                    return Err(Issue::error("IMPORT_IS_OFFERED_REQUIRED"));
                }
            }
            Billing => {
                let service = self
                    .repo
                    .service(text(&v["catalogServiceId"]))?
                    .ok_or(Issue::error("IMPORT_TARGET_RESTRICTED_OR_MISSING"))?;
                if let Some(old) = &current {
                    if mode != Mode::S
                        && ((!blank(&data["priceOverride"])
                            && data["priceOverride"] != old["acceptedTerms"]["price"])
                            || (data.get("dueDate").is_some()
                                && (!blank(&data["dueDate"]) || mode == Mode::O)
                                && self.all("studentCharges")?.values().any(|c| {
                                    c["enrollmentId"] == r.target_id
                                        && day(&c["dueDate"]) != text(&data["dueDate"])
                                })))
                    {
                        return Err(Issue::error("IMPORT_FINANCIAL_ADJUSTMENT_REQUIRED"));
                    }
                    v = old.clone();
                } else {
                    if service.status != "active" {
                        return Err(Issue::error("IMPORT_INACTIVE_REFERENCE"));
                    }
                    if !blank(&v["priceOverride"]) && v["priceOverride"].as_u64().is_none() {
                        return Err(Issue::error("IMPORT_AMOUNT_INVALID"));
                    }
                    v["acceptedTerms"] = json!(
                        service
                            .enroll(
                                r.target_id.clone(),
                                StudentId::new(text(&v["studentId"]))?,
                                v["priceOverride"].as_i64(),
                                None,
                                at
                            )?
                            .accepted_terms
                    );
                }
            }
            Payments => {
                if blank(&v["reference"])
                    || v["amount"].as_u64().unwrap_or(0) == 0
                    || blank(&v["paymentDate"])
                    || !matches!(
                        text(&v["method"]),
                        "cash" | "card" | "bank_transfer" | "mobile_money" | "other"
                    )
                {
                    return Err(Issue::error("IMPORT_PAYMENT_FIELDS_REQUIRED"));
                }
                if let Some(old) = &current {
                    if mode != Mode::S
                        && [
                            "studentId",
                            "amount",
                            "paymentDate",
                            "method",
                            "reference",
                            "notes",
                        ]
                        .iter()
                        .any(|f| v[*f] != old[*f])
                    {
                        return Err(Issue::error("IMPORT_FINANCIAL_REVERSAL_REQUIRED"));
                    }
                    v = old.clone();
                } else if !blank(&v["catalogServiceId"]) {
                    let matched = self
                        .all(Billing.name())?
                        .values()
                        .find(|s| {
                            s["studentId"] == v["studentId"]
                                && s["catalogServiceId"] == v["catalogServiceId"]
                                && (s["status"] == "active" || s["status"].is_null())
                        })
                        .map(|s| text(&s["id"]).to_string())
                        .ok_or(Issue::error("IMPORT_BILLING_REQUIRED"))?;
                    if let Some(dep) = self.staged.get(&(Billing.name().into(), matched)) {
                        r.dependencies.push(dep.clone())
                    }
                }
            }
            _ => {}
        }
        construct(r, &mut v, at)?;
        r.expected_digest = Some(self.repo.fingerprint(&json!(current))?);
        r.current = current;
        r.proposed = Some(v);
        r.outcome = Outcome::Pending;
        Ok(())
    }
}
fn review<R: Imports>(repo: &R, a: &Actor, b: &Batch, at: Instant) -> Result<Vec<Row>> {
    let mut facts = Facts::new(repo, b);
    let files = repo.import_files(&b.id)?;
    let latest: HashMap<_, _> = files.iter().map(|f| (&f.file_id, &f.id)).collect();
    let mut rows = repo.import_rows(&b.id)?;
    rows.retain(|r| latest.get(&r.source.file_id) == Some(&&r.source.revision_id));
    rows.sort_by(|x, y| {
        x.kind
            .template()
            .rank
            .cmp(&y.kind.template().rank)
            .then(x.id.cmp(&y.id))
    });
    let mut supplied = HashMap::new();
    let human_key = |r: &Row| {
        (
            r.kind,
            scalar(&r.values["identifier"]).trim().to_uppercase(),
        )
    };
    for r in rows
        .iter()
        .filter(|r| r.kind.human() && !blank(&r.values["identifier"]))
    {
        *supplied.entry(human_key(r)).or_insert(0) += 1;
    }
    let mut start = 0;
    while start < rows.len() {
        let k = rows[start].kind;
        let end = start + rows[start..].iter().take_while(|r| r.kind == k).count();
        for r in &mut rows[start..end] {
            r.current = None;
            r.proposed = None;
            r.collection = None;
            r.result = None;
            r.dependencies.clear();
            r.resolved_references = Some(Links::new());
            r.issues.retain(|i| i.code == "IMPORT_COLUMN_UNSUPPORTED");
            if supplied.get(&human_key(r)).is_some_and(|n| *n > 1) {
                r.issues
                    .push(Issue::error("IMPORT_DUPLICATE_TARGET").at("identifier"))
            }
            match resolve_mode(&r.values["on_existing"], b.default_on_existing) {
                Ok(mode) => r.effective_mode = mode,
                Err(e) => r.issues.push(Issue::from(e).at("on_existing")),
            }
            if !r.issues.is_empty() {
                r.outcome = Outcome::Blocked;
                continue;
            }
            match facts.prepare(a, r, at) {
                Ok(()) => {
                    r.operation_id = repo.import_id();
                    if let Some(done) = repo.import_outcome(r)? {
                        r.outcome = done.outcome;
                        r.target_id = done.target_id;
                        r.result = done.result;
                        r.operation_id = done.operation_id;
                    }
                }
                Err(e) if e.code == "IMPORT_TRANSIENT_FAILURE" => return Err(Error::Storage),
                Err(e) => r.block(e),
            }
        }
        if k.named() {
            for i in start..end {
                let row = &rows[i];
                if row.current.is_some()
                    || row.target_decision.as_deref() == Some("create")
                    || row.outcome != Outcome::Pending
                {
                    continue;
                }
                let Some(v) = &row.proposed else { continue };
                let scope = |w: &Value| match k {
                    Subjects => w["gradeLevelId"] == v["gradeLevelId"],
                    Chapters => w["subjectId"] == v["subjectId"],
                    _ => true,
                };
                let mut ids = BTreeSet::new();
                let mut staged = false;
                for field in ["name", "shortName"] {
                    let s = normalized_key(field, &v[field]);
                    for id in facts.matching(k.name(), field, &s)? {
                        if id != row.target_id && scope(&facts.records[k.name()][&id]) {
                            ids.insert(id);
                        }
                    }
                    staged |= rows[start..end].iter().any(|other| {
                        other.target_id != row.target_id
                            && other.proposed.as_ref().is_some_and(|data| {
                                scope(data) && normalized_key(field, &data[field]) == s
                            })
                    });
                }
                if staged || !ids.is_empty() {
                    rows[i].block(
                        Issue::error("IMPORT_TARGET_DECISION_REQUIRED")
                            .at("target")
                            .choices(ids.into_iter().collect()),
                    )
                }
            }
        }
        let mut seen = HashMap::new();
        let mut dup = HashSet::new();
        for r in &rows[start..end] {
            let Some(data) = &r.proposed else { continue };
            let fields = k.business_key();
            let mut keys = vec![format!("target:{}", r.target_id)];
            if !fields.is_empty() {
                keys.push(format!(
                    "business:{}",
                    fields
                        .iter()
                        .map(|f| text(&data[*f]).trim().to_uppercase())
                        .collect::<Vec<_>>()
                        .join("\0")
                ))
            }
            for key in keys {
                if let Some(prev) = seen.insert(key, r.id.as_str()) {
                    dup.insert(prev);
                    dup.insert(r.id.as_str());
                }
            }
        }
        let duplicates: Vec<_> = rows[start..end]
            .iter()
            .map(|r| dup.contains(r.id.as_str()))
            .collect();
        for (r, duplicate) in rows[start..end].iter_mut().zip(duplicates) {
            if duplicate && r.outcome == Outcome::Pending {
                r.block(Issue::error("IMPORT_DUPLICATE_TARGET"))
            }
            if matches!(
                k,
                AcademicDisciplines
                    | PlacementStatuses
                    | Classes
                    | Subjects
                    | Students
                    | Teachers
                    | Staff
                    | Guardians
                    | Billing
            ) {
                facts.stage(r)?
            }
        }
        start = end;
    }
    capacity(&mut facts, &mut rows)?;
    collections(&mut facts, &mut rows)?;
    let mut blocked = HashSet::new();
    for row in &mut rows {
        if row.outcome == Outcome::Pending && row.dependencies.iter().any(|id| blocked.contains(id))
        {
            row.block(Issue::error("IMPORT_DEPENDENCY_BLOCKED"))
        }
        if row.outcome.stopped() {
            blocked.insert(row.id.clone());
        }
    }
    Ok(rows)
}
pub(super) fn capacity(facts: &mut Facts<impl Imports>, rows: &mut [Row]) -> Result<()> {
    let mut classes: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if r.kind != Students || r.outcome != Outcome::Pending {
            continue;
        }
        if let Some(id) = r.proposed.as_ref().and_then(|v| v["classGroupId"].as_str())
            && r.current
                .as_ref()
                .is_none_or(|v| v["classGroupId"] != id && r.effective_mode != Mode::S)
        {
            classes.entry(id.into()).or_default().push(i)
        }
    }
    for (id, indices) in classes {
        let Some(group) = facts.get("classGroups", &id)? else {
            continue;
        };
        let Some(limit) = group["capacity"].as_u64() else {
            continue;
        };
        let mut students: HashSet<_> = facts
            .all("enrollments")?
            .values()
            .filter(|v| v["classGroupId"] == id && v["status"] == "active")
            .map(|v| text(&v["studentId"]))
            .collect();
        students.extend(indices.iter().map(|i| rows[*i].target_id.as_str()));
        if students.len() as u64 > limit {
            for i in indices {
                rows[i].block(Issue::error("IMPORT_CLASS_CAPACITY_CONFLICT").at("class"))
            }
        }
    }
    Ok(())
}
fn collections(facts: &mut Facts<impl Imports>, rows: &mut [Row]) -> Result<()> {
    let declarations: BTreeSet<_> = rows
        .iter()
        .filter(|r| r.kind == GuardianRelationships && r.effective_mode == Mode::O)
        .filter_map(|r| {
            r.proposed
                .as_ref()
                .filter(|v| v["completeCollection"] == true)
                .map(|v| (r.source.file_id.clone(), text(&v["guardianId"]).to_owned()))
        })
        .collect();
    for (file, owner) in declarations {
        let group: Vec<_> = rows
            .iter_mut()
            .filter(|r| {
                r.source.file_id == file
                    && r.proposed.as_ref().is_none_or(|v| v["guardianId"] == owner)
            })
            .collect();
        if group
            .iter()
            .any(|r| r.effective_mode != Mode::O || r.outcome.stopped())
        {
            for r in group.into_iter().filter(|r| r.outcome == Outcome::Pending) {
                r.outcome = Outcome::DependencyBlocked;
                r.issues
                    .push(Issue::error("IMPORT_COMPLETE_COLLECTION_REVIEW_REQUIRED"))
            }
            continue;
        }
        let before = facts
            .all("guardianLinks")?
            .values()
            .filter(|link| link["guardianId"] == owner)
            .cloned()
            .collect();
        let collection = Collection {
            owner_id: owner,
            member_ids: group.iter().map(|r| r.id.clone()).collect(),
            before,
        };
        for r in group {
            r.collection = Some(collection.clone())
        }
    }
    Ok(())
}
fn snapshot(rows: &[Row]) -> Value {
    Value::Array(
        rows.iter()
            .map(|r| {
                json!([
                    r.id,
                    r.input_digest,
                    r.expected_digest,
                    r.proposed,
                    r.effective_mode,
                    r.outcome,
                    r.dependencies,
                    r.resolved_references,
                    r.collection,
                    r.target_id,
                    r.issues
                ])
            })
            .collect(),
    )
}
pub fn validate(
    repo: &impl Imports,
    a: &Actor,
    id: &str,
    retry: bool,
    at: Instant,
) -> Result<Detail> {
    let mut b = batch(repo, a, id, true)?;
    if retry {
        b.invalidate(at)
    } else {
        b.mutable()?
    }
    let rows = review(repo, a, &b, at)?;
    for r in &rows {
        if r.proposed.is_some() {
            repo.save_identity(r, false)?
        }
    }
    b.revision += 1;
    b.state = State::Validated;
    b.approval = None;
    b.updated_at = at;
    b.preview_digest =
        Some(repo.fingerprint(&json!([b.revision, b.default_on_existing, snapshot(&rows)]))?);
    repo.save_rows(&rows, at)?;
    repo.save_batch(&b)?;
    detail(repo, a, id)
}
pub fn confirm(
    repo: &impl Imports,
    s: &Session,
    id: &str,
    rev: u32,
    digest: &str,
    at: Instant,
) -> Result<Batch> {
    let a = &s.actor;
    let mut b = batch(repo, a, id, true)?;
    let stale = violation("IMPORT_PREVIEW_STALE");
    if let Some(previous) = repo.approved_preview(id, rev)? {
        return if previous == digest {
            Ok(b)
        } else {
            Err(stale)
        };
    }
    if b.state != State::Validated
        || b.revision != rev
        || b.preview_digest.as_deref() != Some(digest)
    {
        return Err(stale);
    }
    if repo
        .import_files(id)?
        .iter()
        .any(|f| f.template_version != f.kind.template().version)
    {
        return Err(violation("IMPORT_TEMPLATE_OBSOLETE"));
    }
    let rows = review(repo, a, &b, at)?;
    if repo.fingerprint(&json!([rev, b.default_on_existing, snapshot(&rows)]))? != digest {
        return Err(stale);
    }
    if !rows.iter().any(|r| r.outcome == Outcome::Pending) {
        return Err(violation("IMPORT_NO_READY_ROWS"));
    }
    for r in rows.iter().filter(|r| r.outcome == Outcome::Pending) {
        auth::write(a, r.kind)?
    }
    b.approval = Some(Approval {
        staff_member_id: a.profile().actor_id.clone(),
        subject_id: a.profile().subject_id.clone(),
        assurance_level: s.assurance,
        authenticated_at: at,
        approved_at: at,
        revision: rev,
        preview_digest: digest.to_owned(),
    });
    b.work_id = Some(repo.import_id());
    b.state = State::Running;
    b.updated_at = at;
    repo.save_approval(&b)?;
    repo.save_batch(&b)?;
    Ok(b)
}
pub fn candidates(
    repo: &impl Imports,
    a: &Actor,
    id: &str,
    row: &str,
    field: &str,
) -> Result<Value> {
    let b = batch(repo, a, id, true)?;
    let rows = repo.import_rows(id)?;
    let r = rows
        .iter()
        .find(|r| r.id == row)
        .ok_or(violation("IMPORT_ROW_ID_UNKNOWN"))?;
    auth::write(a, r.kind)?;
    let parts = if field == "target" {
        json!([r.kind.name()])
    } else {
        serde_json::from_str(field).map_err(|_| violation("IMPORT_RESOLUTION_INVALID"))?
    };
    let k = text(&parts[0]);
    if k.is_empty() {
        return Err(violation("IMPORT_RESOLUTION_INVALID"));
    }
    auth::read(a, k)?;
    let mut facts = Facts::new(repo, &b);
    let mut list = vec![];
    if let Some(ids) = r
        .issues
        .iter()
        .find(|i| i.column.as_deref() == Some(field))
        .and_then(|i| i.candidates.as_ref())
    {
        for id in ids {
            let candidate = rows
                .iter()
                .find(|r| r.kind.name() == k && r.target_id == *id)
                .and_then(|r| r.proposed.clone())
                .or(facts.get(k, id)?)
                .ok_or(violation("IMPORT_TARGET_RESTRICTED_OR_MISSING"))?;
            list.push(pick(&candidate, &["id", "name", "shortName", "identifier"]));
        }
    }
    Ok(json!({"revision":b.revision,"candidates":list}))
}
pub struct Resolution {
    pub row_id: String,
    pub field: String,
    pub revision: u32,
    pub target: Option<String>,
    pub decision: Option<String>,
}
pub fn resolve(
    repo: &impl Imports,
    a: &Actor,
    id: &str,
    q: Resolution,
    at: Instant,
) -> Result<Detail> {
    let mut b = batch(repo, a, id, true)?;
    b.mutable()?;
    if b.revision != q.revision {
        return Err(violation("IMPORT_PREVIEW_STALE"));
    }
    let mut r = repo
        .import_rows(id)?
        .into_iter()
        .find(|r| r.id == q.row_id && !r.outcome.done())
        .ok_or(violation("IMPORT_ROW_ID_UNKNOWN"))?;
    auth::write(a, r.kind)?;
    let invalid = violation("IMPORT_RESOLUTION_INVALID");
    if q.field == "target" {
        if !r.kind.named() {
            return Err(invalid);
        }
        if !blank(&r.values["target_id"])
            || repo
                .import_identity(r.kind, &r.source_key)?
                .is_some_and(|i| i.bound)
        {
            return Err(violation("IMPORT_IDENTITY_CONFLICT"));
        }
        match (q.decision.as_deref(), q.target) {
            (Some("create"), _) => {
                if r.current.is_some() {
                    r.target_id = repo.import_id()
                }
            }
            (Some("update"), Some(target)) => {
                if Facts::new(repo, &b).get(r.kind.name(), &target)?.is_none() {
                    return Err(violation("IMPORT_TARGET_RESTRICTED_OR_MISSING"));
                }
                r.target_id = target;
            }
            _ => return Err(invalid),
        }
        r.target_decision = q.decision;
    } else {
        let target = q.target.ok_or_else(|| invalid.clone())?;
        if !r.issues.iter().any(|i| {
            i.column.as_deref() == Some(&q.field)
                && i.candidates
                    .as_ref()
                    .is_some_and(|ids| ids.contains(&target))
        }) {
            return Err(invalid);
        }
        r.reference_selections
            .get_or_insert_default()
            .insert(q.field, target);
    }
    repo.save_rows(&[r], at)?;
    b.invalidate(at);
    repo.save_batch(&b)?;
    validate(repo, a, id, false, at)
}
