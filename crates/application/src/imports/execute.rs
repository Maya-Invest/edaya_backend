use super::*;
use crate::{
    curriculum, family, finance, intake, link::Issuer, logbook, people, placement, staff, teaching,
};
use edaya_domain::{OfferingId, StudentId, imports::ImportKind::*, intake::LabelKind};
use preview::{REL, annual, instants, pick, project, registration, remove};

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
fn apply(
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
fn grant_session(repo: &impl Imports, b: &Batch, at: Instant) -> Result<Session> {
    let consent = b
        .approval
        .as_ref()
        .filter(|v| {
            v.revision == b.revision && Some(&v.preview_digest) == b.preview_digest.as_ref()
        })
        .ok_or(Error::Forbidden)?;
    let principal = Principal {
        subject: consent.subject_id.clone(),
        assurance: consent.assurance_level,
        teacher_scope: None,
    };
    let s = crate::current_session(
        repo,
        &b.school_id,
        &principal,
        crate::Selection {
            kind: Some(Kind::Staff),
            actor_id: Some(consent.staff_member_id.clone()),
            year: Some(b.academic_year_id.clone()),
        },
        at,
    )?;
    auth::owner(&s.actor, b)?;
    Ok(s)
}
fn run(
    repo: &impl Imports,
    b: &Batch,
    group: &mut [Row],
    issuer: &Issuer<'_>,
    at: Instant,
) -> Result<()> {
    let session = grant_session(repo, b, at)?;
    let a = &session.actor;
    let mut facts = Facts::new(repo, b);
    let mut prepared = Vec::new();
    for r in group.iter() {
        if r.outcome.done() {
            continue;
        }
        let mut row = r.clone();
        row.resolved_references = Some(Links::new());
        row.dependencies.clear();
        facts.prepare(a, &mut row, at).map_err(|e| {
            if e.code == "IMPORT_TRANSIENT_FAILURE" {
                Error::Storage
            } else if e.code == "IMPORT_ACCESS_DENIED" {
                Error::Forbidden
            } else {
                violation("IMPORT_TARGET_CHANGED")
            }
        })?;
        let generated =
            r.kind == ClassOfferings && r.current.is_none() && !r.dependencies.is_empty();
        let mut proposal = r.proposed.clone();
        if let (Some(old), Some(new)) = (&mut proposal, &row.proposed)
            && r.kind == TeacherAssignments
            && text(&old["classSubjectId"]).starts_with("pending:")
        {
            old["classSubjectId"] = new["classSubjectId"].clone();
        }
        if r.resolved_references != row.resolved_references
            || (!generated
                && (r.expected_digest != row.expected_digest
                    || r.target_id != row.target_id
                    || proposal != row.proposed))
        {
            return Err(violation("IMPORT_TARGET_CHANGED"));
        }
        prepared.push(row)
    }
    if let Some(collection) = group.first().and_then(|r| r.collection.as_ref()) {
        let before: Vec<_> = facts
            .all("guardianLinks")?
            .values()
            .filter(|l| l["guardianId"] == collection.owner_id)
            .cloned()
            .collect();
        if collection.before != before {
            return Err(violation("IMPORT_TARGET_CHANGED"));
        }
        a.manage_guardian()?;
        for link in &before {
            if !group.iter().any(|r| {
                r.proposed
                    .as_ref()
                    .is_some_and(|v| v["studentId"] == link["studentId"])
            }) {
                repo.remove_import_link(&collection.owner_id, text(&link["id"]))?
            }
        }
    }
    for (r, prepared) in group.iter_mut().filter(|r| !r.outcome.done()).zip(prepared) {
        let unchanged = prepared.current.is_some() && prepared.current == prepared.proposed;
        let skip = prepared.current.is_some() && r.effective_mode == Mode::S;
        let result = if unchanged || skip {
            json!({"targetId":prepared.target_id})
        } else {
            apply(repo, a, b, &prepared, issuer, at)?
        };
        r.target_id = prepared.target_id;
        r.result = Some(result);
        r.outcome = if prepared.current.is_none() {
            Outcome::Created
        } else if skip || unchanged && matches!(r.kind, Billing | Payments) {
            Outcome::Skipped
        } else if unchanged && r.collection.is_none() {
            Outcome::Unchanged
        } else {
            Outcome::Updated
        };
        repo.save_identity(r, true)?;
        repo.save_outcome(r)?;
    }
    repo.save_rows(group, at)
}
/// A failure is recorded in a separate transaction, after all row effects roll back.
pub struct Attempt {
    batch: String,
    revision: u32,
    operations: Vec<String>,
    issue: Issue,
}
pub fn failed(repo: &impl Imports, attempt: Attempt, at: Instant) -> Result<()> {
    let Some(b) = repo.import_batch(&attempt.batch)? else {
        return Ok(());
    };
    if b.revision != attempt.revision || b.state != State::Running {
        return Ok(());
    }
    let mut rows = repo.import_rows(&b.id)?;
    rows.retain(|r| r.outcome == Outcome::Pending && attempt.operations.contains(&r.operation_id));
    for row in &mut rows {
        row.block(attempt.issue.clone())
    }
    repo.save_rows(&rows, at)
}
pub fn advance(
    repo: &impl Imports,
    issuer: &Issuer<'_>,
    at: Instant,
    mark: impl FnOnce(Attempt),
) -> Result<bool> {
    let Some(mut b) = repo.import_running()? else {
        return Ok(false);
    };
    let mut rows = repo.import_rows(&b.id)?;
    rows.sort_by_key(|r| r.kind.template().rank);
    let before: HashMap<_, _> = rows.iter().map(|r| (r.id.clone(), r.outcome)).collect();
    let mut facts = Facts::new(repo, &b);
    preview::capacity(&mut facts, &mut rows)?;
    let mut changed = vec![];
    for r in &mut rows {
        if r.outcome == Outcome::Pending
            && r.dependencies
                .iter()
                .any(|id| before.get(id).is_none_or(|s| s.stopped()))
        {
            r.block(Issue::error("IMPORT_DEPENDENCY_BLOCKED"))
        }
        if r.outcome != before[&r.id] {
            changed.push(r.clone())
        }
    }
    if !changed.is_empty() {
        repo.save_rows(&changed, at)?;
        return Ok(true);
    }
    let pending = rows.iter().filter(|r| r.outcome == Outcome::Pending);
    if pending.clone().next().is_none() {
        b.state = State::Completed;
        b.work_id = None;
        b.updated_at = at;
        repo.save_batch(&b)?;
        return Ok(true);
    }
    for r in pending {
        let group: Vec<_> = if let Some(c) = &r.collection {
            rows.iter()
                .filter(|m| c.member_ids.contains(&m.id))
                .collect()
        } else {
            vec![r]
        };
        if group.iter().any(|g| {
            g.dependencies
                .iter()
                .any(|id| before.get(id).is_none_or(|s| !s.done()))
        }) {
            continue;
        }
        let mut group = group.into_iter().cloned().collect::<Vec<_>>();
        if let Err(e) = run(repo, &b, &mut group, issuer, at) {
            if e != Error::Storage {
                mark(Attempt {
                    batch: b.id,
                    revision: b.revision,
                    operations: group.iter().map(|r| r.operation_id.clone()).collect(),
                    issue: Issue::from(e.clone()),
                });
            }
            return Err(e);
        }
        return Ok(true);
    }
    for row in rows.iter_mut().filter(|r| r.outcome == Outcome::Pending) {
        row.block(Issue::error("IMPORT_DEPENDENCY_BLOCKED"))
    }
    repo.save_rows(&rows, at)?;
    Ok(true)
}
