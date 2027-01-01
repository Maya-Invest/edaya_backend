use super::*;

fn save_link(repo: &impl Imports, a: &Actor, row: &Value, at: Instant) -> Result<bool> {
    let guardian = ActorId::new(text(&row["guardianId"]))?;
    let student = StudentId::new(text(&row["studentId"]))?;
    let create = repo.relationship(&guardian, &student)?.is_none();
    let mut cmd = pick(row, REL);
    cmd["guardianId"] = json!(guardian);
    cmd["studentId"] = json!(student);
    if create {
        cmd["id"] = row["id"].clone()
    }
    family::link(repo, a, decode!(cmd), create, at)?;
    Ok(create)
}
pub(super) fn apply(
    repo: &impl Imports,
    a: &Actor,
    b: &Batch,
    r: &Row,
    issuer: &Issuer<'_>,
    at: Instant,
) -> Result<Value> {
    let v = r.proposed.as_ref().ok_or(Error::Storage)?;
    let id = &r.target_id;
    let mut result = json!({"targetId":id});
    let mut fields = project(r.kind, v);
    let edit = r.current.is_some();
    match r.kind {
        AcademicDisciplines | PlacementStatuses => {
            let label = if r.kind == AcademicDisciplines {
                LabelKind::Discipline
            } else {
                LabelKind::Placement
            };
            intake::configure(
                repo,
                a,
                label,
                decode!(pick(v, &["id", "name", "shortName", "isActive"])),
                at,
            )?;
        }
        Classes => {
            if edit {
                let mut q = pick(v, &["name", "shortName", "capacity", "attendanceMode"]);
                q["classGroupId"] = json!(id);
                curriculum::update_class(repo, a, decode!(q))?;
            } else {
                curriculum::create_class(repo, a, decode!(fields), at)?;
            }
        }
        Subjects => {
            remove(&mut fields, &["schoolId"]);
            if edit {
                remove(&mut fields, &["id", "academicYearId", "gradeLevelId"]);
                fields["subjectId"] = json!(id);
                // The review compared this subject with what the school has now. A
                // file that makes it required or optional uses the current rosters.
                fields["expectedParticipationRevisions"] = repo
                    .subject_offerings(&crate::domain::AcademicSubjectId::new(id)?)?
                    .into_iter()
                    .map(|row| (row.id.to_string(), json!(row.participation_revision)))
                    .collect::<serde_json::Map<_, _>>()
                    .into();
            }
            curriculum::subject(repo, a, decode!(fields), edit, at)?;
        }
        Students | Teachers | Guardians | Staff => {
            if edit {
                remove(
                    &mut fields,
                    &[
                        "id",
                        "schoolId",
                        "academicYearId",
                        "isActive",
                        "status",
                        "enrolledAt",
                        "classGroupId",
                    ],
                );
                instants(&mut fields);
                match r.kind {
                    Students => {
                        fields["studentId"] = json!(id);
                        people::edit_student(
                            repo,
                            a,
                            people::Edit::Profile(Box::new(decode!(fields))),
                        )?;
                    }
                    Teachers => {
                        fields["teacherId"] = json!(id);
                        teaching::edit(repo, a, decode!(fields))?;
                        if let Some(active) = v["isActive"].as_bool() {
                            teaching::status(repo, a, &ActorId::new(id)?, active)?;
                        }
                    }
                    Staff => {
                        fields["staffId"] = json!(id);
                        staff::edit(repo, a, decode!(fields))?;
                        if let Some(active) = v["isActive"].as_bool() {
                            staff::status(repo, a, &ActorId::new(id)?, active)?;
                        }
                    }
                    _ => {
                        fields["guardianId"] = json!(id);
                        family::update(repo, a, decode!(fields))?;
                    }
                }
            } else {
                let cmd = registration(r.kind, v, r);
                match r.kind {
                    Students => {
                        people::register_student(repo, a, decode!(cmd), at)?;
                        result["studentsRegistered"] = json!(1);
                    }
                    Guardians => {
                        people::register_guardian(repo, a, decode!(cmd), issuer, at)?;
                    }
                    Teachers => {
                        people::register_teacher(repo, a, decode!(cmd), issuer, at)?;
                    }
                    _ => {
                        people::register_staff(repo, a, decode!(cmd), issuer, at)?;
                    }
                }
            }
            if matches!(r.kind, Students | Teachers)
                && annual(r.kind).iter().any(|f| v.get(*f).is_some())
            {
                let mut profile = pick(v, annual(r.kind));
                profile["academicYearId"] = json!(b.academic_year_id);
                if r.kind == Students {
                    profile["studentId"] = json!(id);
                    intake::student(repo, a, decode!(profile), at)?;
                } else {
                    profile["teacherId"] = json!(id);
                    intake::teacher(repo, a, decode!(profile), at)?;
                }
                result["annualProfilesSaved"] = json!(1);
            }
            if r.kind == Students
                && !blank(&v["classGroupId"])
                && r.current
                    .as_ref()
                    .is_none_or(|cur| cur["classGroupId"] != v["classGroupId"])
            {
                let enrollment = format!("{}:enrollment", r.operation_id);
                let mut date = pick(v, &["enrolledAt"]);
                instants(&mut date);
                if let Some(prior) = r
                    .current
                    .as_ref()
                    .and_then(|cur| cur["enrollmentId"].as_str())
                {
                    placement::transfer(
                        repo,
                        a,
                        decode!(
                            json!({"enrollmentId":prior,"nextEnrollmentId":enrollment,"nextClassGroupId":v["classGroupId"],"effectiveAt":date["enrolledAt"],"acknowledgedDroppedSubjectIds":[]})
                        ),
                        at,
                    )?;
                    result["studentsTransferred"] = json!(1);
                } else {
                    placement::enroll(
                        repo,
                        a,
                        decode!(
                            json!({"id":enrollment,"studentId":id,"classGroupId":v["classGroupId"],"enrolledAt":date["enrolledAt"]})
                        ),
                        at,
                    )?;
                }
                result["studentsEnrolled"] = json!(1);
            }
            if r.kind == Guardians {
                let mut created = 0;
                for item in v["studentRelationships"].as_array().into_iter().flatten() {
                    if save_link(repo, a, item, at)? {
                        created += 1
                    }
                }
                if created > 0 {
                    result["guardianLinksCreated"] = json!(created)
                }
            }
        }
        GuardianRelationships => {
            if save_link(repo, a, v, at)? {
                result["guardianLinksCreated"] = json!(1)
            }
        }
        TeacherAssignments => {
            let mut q = pick(
                v,
                &[
                    "id",
                    "teacherId",
                    "kind",
                    "classSubjectId",
                    "responsibility",
                    "startsAt",
                    "endsAt",
                ],
            );
            q["academicYearId"] = json!(b.academic_year_id);
            if v["kind"] == "homeroom" {
                q["classGroupId"] = v["classGroupId"].clone()
            }
            instants(&mut q);
            teaching::assign(repo, a, decode!(q), at)?;
        }
        ClassOfferings => {
            let row = repo
                .offering_row(&OfferingId::new(id)?)?
                .ok_or(violation("IMPORT_OFFERING_NOT_FOUND"))?;
            curriculum::offer(
                repo,
                a,
                decode!(
                    json!({"classSubjectId":id,"expectedParticipationRevision":row.participation_revision,"isOffered":v["isOffered"]})
                ),
                at,
            )?;
        }
        Chapters => {
            logbook::configure(
                repo,
                a,
                decode!(pick(
                    v,
                    &[
                        "id",
                        "subjectId",
                        "name",
                        "shortName",
                        "description",
                        "sequenceOrder"
                    ]
                )),
                at,
            )?;
        }
        Billing => {
            let mut cmd = pick(v, &["id", "catalogServiceId", "priceOverride", "dueDate"]);
            cmd["studentIds"] = json!([v["studentId"]]);
            instants(&mut cmd);
            finance::enroll(repo, a, decode!(cmd), at)?;
            result["billingEnrollmentsCreated"] = json!(1);
        }
        Payments => {
            let mut cmd = pick(
                v,
                &[
                    "id",
                    "studentId",
                    "amount",
                    "paymentDate",
                    "method",
                    "reference",
                    "notes",
                ],
            );
            cmd["academicYearId"] = json!(b.academic_year_id);
            instants(&mut cmd);
            cmd["allocation"] = if blank(&v["catalogServiceId"]) {
                json!({"mode":"account_only"})
            } else {
                let subscription = repo
                    .assignments_for_fee(
                        text(&v["catalogServiceId"]),
                        &StudentId::new(text(&v["studentId"]))?,
                    )?
                    .into_iter()
                    .find(|e| e.status == "active" && e.academic_year_id == b.academic_year_id)
                    .ok_or(violation("IMPORT_BILLING_REQUIRED"))?;
                let charges = repo.import_records("studentCharges", &b.academic_year_id)?;
                let mut matches = charges
                    .iter()
                    .filter(|c| c["enrollmentId"] == subscription.id);
                let charge = matches.next().ok_or(violation("IMPORT_CHARGE_REQUIRED"))?;
                if matches.next().is_some() {
                    return Err(violation("IMPORT_MATCH_AMBIGUOUS"));
                }
                json!({"mode":"targeted","targets":[{"chargeId":charge["id"],"amount":v["amount"]}]})
            };
            finance::record(repo, a, false, decode!(cmd), at)?;
            result["paymentsPosted"] = json!(1);
        }
    }
    Ok(result)
}
