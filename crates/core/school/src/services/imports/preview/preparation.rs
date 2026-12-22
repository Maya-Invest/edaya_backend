use super::*;

impl<R: Imports> Facts<'_, R> {
    fn find(&mut self, r: &Row, data: &Value) -> Check<Option<Value>> {
        let k = r.kind;
        let explicit = text(&r.values["target_id"]);
        if !explicit.is_empty() {
            return self
                .get(k.name(), explicit)?
                .map(Some)
                .ok_or(Issue::error("IMPORT_TARGET_RESTRICTED_OR_MISSING").at("target_id"));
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
    pub(in crate::services::imports) fn prepare(
        &mut self,
        a: &Actor,
        r: &mut Row,
        identity: Option<&Identity>,
        at: Instant,
    ) -> Check<()> {
        let k = r.kind;
        auth::write(a, k)?;
        let mut data = normalize_cells(k, &r.values, at)
            .map_err(|(e, field)| Issue::from(e).at(r.column_for(field)))?;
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
                let mut issue =
                    Issue::error("IMPORT_BIRTH_DATE_REVIEW").at(r.column_for("birthDate"));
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
                return Err(
                    Issue::error("IMPORT_IDENTIFIER_IMMUTABLE").at(r.column_for("identifier"))
                );
            }
            r.target_id = text(&orig["id"]).to_owned();
            current = Some(self.projected(k, &orig)?);
        }
        if identity.is_some_and(|i| i.bound && i.target_id != r.target_id) {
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
                        return Err(Issue::error("IMPORT_ENROLLMENT_DATE_REQUIRED")
                            .at(r.column_for("enrolledAt")));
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
                    return Err(
                        Issue::error("IMPORT_IS_OFFERED_REQUIRED").at(r.column_for("isOffered"))
                    );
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
                        return Err(
                            Issue::error("IMPORT_AMOUNT_INVALID").at(r.column_for("priceOverride"))
                        );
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
                for (field, invalid) in [
                    ("reference", blank(&v["reference"])),
                    ("amount", v["amount"].as_u64().unwrap_or(0) == 0),
                    ("paymentDate", blank(&v["paymentDate"])),
                    (
                        "method",
                        !matches!(
                            text(&v["method"]),
                            "cash" | "card" | "bank_transfer" | "mobile_money" | "other"
                        ),
                    ),
                ] {
                    if invalid {
                        return Err(
                            Issue::error("IMPORT_PAYMENT_FIELDS_REQUIRED").at(r.column_for(field))
                        );
                    }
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
        construct(r, &mut v, at).map_err(|err| {
            let issue = Issue::from(err);
            // Report missing names after merging, so a partial update can omit them.
            let names: &[&str] = match k {
                Guardians => &["lastName"],
                _ if k.human() => &["firstName", "lastName"],
                _ if k.named() => &["name"],
                _ => &[],
            };
            match names.iter().find(|name| blank(&v[**name])) {
                Some(name) => issue.at(r.column_for(name)),
                None => issue,
            }
        })?;
        r.expected_digest = Some(self.repo.fingerprint(&json!(current))?);
        r.current = current;
        r.proposed = Some(v);
        r.outcome = Outcome::Pending;
        Ok(())
    }
}
