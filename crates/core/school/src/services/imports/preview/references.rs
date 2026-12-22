use super::*;

// Only field and value participate in stored selection keys and approval digests.
// The source column is used solely for diagnostics that require editing the file.
#[derive(serde::Serialize)]
struct Assertion {
    #[serde(skip)]
    source: String,
    field: &'static str,
    value: Value,
}

pub(in crate::services::imports) struct Facts<'a, R> {
    pub(super) repo: &'a R,
    pub(super) b: &'a Batch,
    pub(super) records: HashMap<String, Records>,
    pub(super) by_field: HashMap<(String, String), Index>,
    pub(super) staged: HashMap<(String, String), String>,
}
pub(super) fn normalized_key(field: &str, v: &Value) -> String {
    let s = text(v);
    match field {
        "id" => s.to_owned(),
        "identifier" => identifier_key(s),
        _ => reference_text(s),
    }
}
impl<'a, R: Imports> Facts<'a, R> {
    pub(in crate::services::imports) fn new(repo: &'a R, b: &'a Batch) -> Self {
        Self {
            repo,
            b,
            records: HashMap::new(),
            by_field: HashMap::new(),
            staged: HashMap::new(),
        }
    }
    /// Cache profiles and enrollments for an export page or a matched person
    /// during execution. Reference lookups retain the selected year scope.
    pub(in crate::services::imports) fn for_export(
        repo: &'a R,
        b: &'a Batch,
        kind: ImportKind,
        page: &[Value],
    ) -> Result<Self> {
        let mut facts = Self::new(repo, b);
        let keys: &[&str] = match kind {
            Students => &["studentAcademicYearProfiles", "enrollments"],
            Teachers => &["teacherAcademicYearProfiles"],
            _ => return Ok(facts),
        };
        let people: Vec<_> = page.iter().map(|v| text(&v["id"])).collect();
        for &key in keys {
            let values = repo.import_person_records(key, &b.academic_year_id, &people)?;
            facts.cache(key, values);
        }
        Ok(facts)
    }
    pub(super) fn cache(&mut self, key: &str, values: Vec<Value>) {
        self.records.insert(
            key.into(),
            values
                .into_iter()
                .map(|v| (text(&v["id"]).to_string(), v))
                .collect(),
        );
    }
    pub(in crate::services::imports) fn all(&mut self, k: &str) -> Result<&Records> {
        if !self.records.contains_key(k) {
            let values = self.repo.import_records(k, &self.b.academic_year_id)?;
            self.cache(k, values);
        }
        self.records.get(k).ok_or(Error::Storage)
    }
    pub(in crate::services::imports) fn get(&mut self, k: &str, id: &str) -> Result<Option<Value>> {
        Ok(self.all(k)?.get(id).cloned())
    }
    pub(super) fn matching(&mut self, k: &str, field: &str, s: &str) -> Result<BTreeSet<String>> {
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
    pub(super) fn stage(&mut self, r: &Row) -> Result<()> {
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
        assertions: &[Assertion],
        grade: &str,
    ) -> Check<String> {
        auth::read(a, k)?;
        let parent = if grade.is_empty() {
            json!({})
        } else {
            json!({"gradeLevelId":grade})
        };
        let field = json!([k, assertions, parent]).to_string();
        let first = assertions.first().ok_or(Error::Storage)?;
        if k == "subjects" && grade.is_empty() && !assertions.iter().any(|v| v.field == "id") {
            return Err(
                Issue::error("IMPORT_REFERENCE_SCOPE_REQUIRED").at(r.column_for(&first.source))
            );
        }
        let mut found: Option<BTreeSet<String>> = None;
        for condition in assertions {
            let key = condition.field;
            let matches = self.matching(k, key, &normalized_key(key, &condition.value))?;
            let matches = matches
                .into_iter()
                .filter(|id| grade.is_empty() || self.records[k][id]["gradeLevelId"] == grade)
                .collect::<BTreeSet<_>>();
            if matches.is_empty() {
                return Err(
                    Issue::error("IMPORT_REFERENCE_UNRESOLVED").at(r.column_for(&condition.source))
                );
            }
            if let Some(before) = found.as_mut() {
                before.retain(|id| matches.contains(id));
                if before.is_empty() {
                    return Err(Issue::error("IMPORT_REFERENCE_CONFLICTING")
                        .at(r.column_for(&condition.source)));
                }
            } else {
                found = Some(matches)
            }
        }
        let found = found.ok_or(Error::Storage)?;
        let id = if let Some(selected) = r.reference_selections.as_ref().and_then(|m| m.get(&field))
        {
            if !found.contains(selected) {
                return Err(
                    Issue::error("IMPORT_REFERENCE_UNRESOLVED").at(r.column_for(&first.source))
                );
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
    pub(super) fn references(&mut self, a: &Actor, r: &mut Row, v: &mut Value) -> Check<()> {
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
                let value = if suffix.is_empty() {
                    v[&name].clone()
                } else {
                    v.as_object_mut()
                        .ok_or(Error::Storage)?
                        .remove(&name)
                        .unwrap_or_default()
                };
                if !blank(&value) {
                    assertions.push(Assertion {
                        source: name,
                        field: kind,
                        value,
                    });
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
            let id = self.resolve(a, r, key, &assertions, &grade)?;
            if matches!(key, "academicDisciplines" | "placementStatuses")
                && self.records[key][&id]["isActive"] == false
            {
                return Err(Issue::error("IMPORT_INACTIVE_REFERENCE")
                    .at(r.column_for(&assertions[0].source)));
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
                        let id = self.resolve(
                            a,
                            r,
                            key,
                            &[Assertion {
                                source: field.to_owned(),
                                field: kind,
                                value: json!(item),
                            }],
                            "",
                        )?;
                        if key == "academicDisciplines"
                            && self.records[key][&id]["isActive"] == false
                        {
                            return Err(
                                Issue::error("IMPORT_INACTIVE_REFERENCE").at(r.column_for(field))
                            );
                        }
                        ids.insert(id);
                    }
                    if ids.is_empty() {
                        return Err(
                            Issue::error("IMPORT_REFERENCE_UNRESOLVED").at(r.column_for(field))
                        );
                    }
                    if combined.as_ref().is_some_and(|prev| prev != &ids) {
                        return Err(
                            Issue::error("IMPORT_REFERENCE_CONFLICTING").at(r.column_for(field))
                        );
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
    pub(in crate::services::imports) fn projected(
        &mut self,
        k: ImportKind,
        orig: &Value,
    ) -> Result<Value> {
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
