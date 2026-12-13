use super::*;

fn student_source(repo: &impl Documents, school: &School, q: &Issue) -> Result<Source> {
    let key = q.template_key.as_str();
    let (student, enrollment) = if matches!(key, "student-id-card.v1" | "convocation.v1") {
        let id = StudentId::new(&q.source_id)?;
        let row = repo.registered_student(&id)?.ok_or_else(missing)?;
        let enrollment = repo.history(&id)?.into_iter().find(Enrollment::active);
        (row, enrollment)
    } else {
        let row = repo
            .enrollment(&EnrollmentId::new(&q.source_id)?)?
            .ok_or_else(missing)?;
        (repo.student(&row.student_id)?, Some(row))
    };
    let year = school_year(
        repo,
        enrollment
            .as_ref()
            .map(|e| &e.academic_year_id)
            .or(q.academic_year_id.as_ref())
            .ok_or_else(missing)?,
    )?;
    let class = enrollment
        .as_ref()
        .map(|e| repo.class(&e.class_group_id))
        .transpose()?;
    let mut facts = Facts::from_school(school, &year, true);
    let name = student_name(&student);
    facts.student_name = Some(name.clone());
    facts.class_label = class.as_ref().map(|c| c.name.clone());
    facts.matricule = student.identifier.clone();
    let identifier = student.identifier.as_deref().unwrap_or("undefined");
    let version = match key {
        "convocation.v1" => {
            let f = q.staff_fields.as_ref().ok_or_else(missing)?;
            let fields = [&f.recipient, &f.date, &f.location, &f.reason]
                .into_iter()
                .map(|v| v.as_deref().filter(|v| !v.is_empty()).ok_or_else(missing))
                .collect::<Result<Vec<_>>>()?;
            facts.staff_fields = Some(f.clone());
            fields.join("|")
        }
        "student-id-card.v1" => {
            let e = enrollment.ok_or_else(missing)?;
            let portrait = student.photo_attachment_id.as_ref().ok_or_else(|| {
                conflict(
                    "DOCUMENT_ASSET_MISSING",
                    "An approved portrait is required for a student ID card",
                )
            })?;
            facts.birth_date = student.birth_date;
            format!("{portrait}:{}:{identifier}", e.id)
        }
        _ => {
            let e = enrollment.ok_or_else(missing)?;
            if year.status != "published" || key == "schooling-certificate.v1" && !e.active() {
                return Err(unpublished());
            }
            if key == "withdrawal-certificate.v1" && e.end_reason() != Some("withdrawn") {
                return Err(missing());
            }
            let status = if e.active() { "active" } else { "closed" };
            facts.status = Some(status.into());
            facts.end_reason = e.end_reason().map(str::to_owned);
            facts.ended_at = e.ended_at();
            format!(
                "{status}:{}:{}:{}:{name}:{identifier}",
                e.end_reason().unwrap_or(""),
                e.ended_at().map(iso).unwrap_or_default(),
                iso(e.enrolled_at)
            )
        }
    };
    Ok(Source {
        version,
        student: Some(student),
        class,
        year,
        facts,
    })
}
fn operational(
    repo: &impl Documents,
    school: &School,
    q: &mut Issue,
    now: Instant,
) -> Result<Source> {
    let key = q.template_key.as_str();
    let attendance = key == "attendance-sheet.v1";
    let teacher = key == "teacher-timetable.v1";
    let (id, day) = if attendance {
        q.source_id
            .split_once(':')
            .map_or((q.source_id.as_str(), None), |(v, d)| {
                (v, Some(d.to_owned()))
            })
    } else {
        (q.source_id.as_str(), None)
    };
    let (year, class) = if teacher {
        (
            school_year(repo, q.academic_year_id.as_ref().ok_or_else(missing)?)?,
            None,
        )
    } else {
        let c = repo
            .classes()?
            .into_iter()
            .find(|v| v.id.as_str() == id)
            .ok_or_else(missing)?;
        if !attendance
            && q.academic_year_id
                .as_ref()
                .is_some_and(|id| id != &c.academic_year_id)
        {
            return Err(missing());
        }
        (school_year(repo, &c.academic_year_id)?, Some(c))
    };
    let mut facts = Facts::from_school(school, &year, false);
    facts.class_label = class.as_ref().map(|v| v.name.clone());
    let version = if key == "class-roster.v1" || attendance {
        let c = class.as_ref().ok_or_else(missing)?;
        let students = repo.active_students(&c.id)?;
        facts.names = students.iter().map(student_name).collect();
        facts.names.sort_by_key(|v| v.to_lowercase());
        if attendance {
            let day = day.unwrap_or(facts.day(now)?);
            q.source_id = format!("{}:{day}", c.id);
            facts.date = Some(day);
            format!("{}:{}", q.source_id, facts.names.join(","))
        } else {
            let mut ids = students.iter().map(|v| v.id.as_str()).collect::<Vec<_>>();
            ids.sort_unstable();
            ids.join(",")
        }
    } else {
        let classes = repo
            .classes()?
            .into_iter()
            .filter(|c| {
                c.academic_year_id == year.id && class.as_ref().is_none_or(|v| v.id == c.id)
            })
            .collect::<Vec<_>>();
        let scope = LessonScope {
            classes: classes.iter().map(|c| c.id.clone()).collect(),
            lessons: vec![],
            subjects: vec![],
        };
        if teacher {
            let id = ActorId::new(&q.source_id)?;
            let t = repo.teachers(Some(&id))?.pop().ok_or_else(missing)?;
            facts.teacher_name = Some(format!("{} {}", t.first_name, t.last_name))
        }
        let mut versions = vec![];
        for row in repo.sessions(&scope, None)? {
            if !row.timetable_generated
                || row.status == calendar::Status::Cancelled
                || teacher
                    && !row
                        .timetable_teacher_ids
                        .iter()
                        .any(|v| v.as_str() == q.source_id)
            {
                continue;
            }
            let prefix = if teacher {
                format!("{}:", row.class_group_id)
            } else {
                String::new()
            };
            versions.push(format!(
                "{}:{}:{}:{prefix}{}",
                row.id,
                iso(row.starts_at),
                iso(row.ends_at),
                row.display_label
            ));
            facts.sessions.push(SessionLine {
                starts_at: row.starts_at,
                class_label: classes
                    .iter()
                    .find(|c| c.id == row.class_group_id)
                    .map(|c| c.name.clone())
                    .ok_or(Error::Storage)?,
                display_label: row.display_label,
            })
        }
        if versions.is_empty() {
            return Err(conflict(
                "DOCUMENT_TIMETABLE_EMPTY",
                "No timetable sessions exist",
            ));
        }
        versions.join("|")
    };
    Ok(Source {
        version,
        student: None,
        class,
        year,
        facts,
    })
}
pub(super) fn source(
    repo: &impl Documents,
    school: &School,
    q: &mut Issue,
    now: Instant,
) -> Result<Source> {
    match q.template_key.as_str() {
        "logbook.v1" => diary::source(repo, school, q, now),
        "annual-transcript.v1" => bulletins::transcript(repo, school, q),
        "incident-report.v1" => incident_source(repo, school, q),
        "invoice.v1"
        | "receipt.v1"
        | "settlement-quittance.v1"
        | "account-statement.v1"
        | "payment-reminder.v1" => ledger::financial_source(repo, school, q, now),
        "annual-report-card.v1" | "report-card.v1" => {
            bulletins::report_source(repo, school, q, now)
        }
        "student-id-card.v1"
        | "convocation.v1"
        | "withdrawal-certificate.v1"
        | "schooling-certificate.v1"
        | "enrollment-record.v1" => student_source(repo, school, q),
        "class-roster.v1"
        | "class-timetable.v1"
        | "teacher-timetable.v1"
        | "attendance-sheet.v1" => operational(repo, school, q, now),
        _ => Err(conflict(
            "DOCUMENT_TEMPLATE_UNSUPPORTED",
            "This document source is unavailable",
        )),
    }
}
fn incident_source(repo: &impl Documents, school: &School, q: &Issue) -> Result<Source> {
    use incidents::Role;
    let row = repo
        .incident(&q.source_id)?
        .filter(|r| r.school_id == school.id)
        .ok_or_else(missing)?;
    let class = row
        .class_group_id
        .as_ref()
        .map(|id| repo.class(id))
        .transpose()?;
    let year = school_year(
        repo,
        class
            .as_ref()
            .map(|c| &c.academic_year_id)
            .or(q.academic_year_id.as_ref())
            .ok_or_else(missing)?,
    )?;
    let mut facts = Facts::from_school(school, &year, false);
    for p in repo.participants_of(std::slice::from_ref(&row.id))? {
        let role = match p.role {
            Role::Subject => "subject",
            Role::Victim => "victim",
            Role::Witness => "witness",
        };
        facts
            .names
            .push(match repo.registered_student(&p.student_id)? {
                Some(v) => format!("{} ({role})", student_name(&v)),
                None => p.student_id.to_string(),
            });
    }
    let mut reporters = vec![];
    if repo.staff(&row.reporter_id)?.is_none()
        && let Some(t) = repo
            .teachers(Some(&row.reporter_id))?
            .into_iter()
            .find(|t| t.school_id == school.id && t.id == row.reporter_id)
    {
        reporters.push(Signer {
            teacher_id: t.id,
            name: format!("{} {}", t.first_name, t.last_name),
            signature_attachment_id: t.signature_attachment_id,
        });
    }
    let mut paragraphs = vec![row.title];
    if !row.description.is_empty() {
        paragraphs.push(row.description);
    }
    facts.incident = Some(IncidentFacts {
        at: row.date,
        paragraphs,
        reporters,
    });
    Ok(Source {
        version: format!("{}:{}:{}", row.id, row.status, iso(row.updated_at)),
        student: None,
        class,
        year,
        facts,
    })
}
