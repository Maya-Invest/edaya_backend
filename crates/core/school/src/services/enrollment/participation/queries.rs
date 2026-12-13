use super::*;

fn allowed(session: &Session, class: &Class, offering: &ClassSubject) -> bool {
    let actor = &session.actor;
    if actor.profile().school_id != class.school_id
        || actor.year().is_some_and(|y| *y != class.academic_year_id)
        || offering.class_group_id != class.id
    {
        return false;
    }
    if let Some(ctx) = &session.teaching {
        return ctx.homerooms.contains(&class.id) || ctx.offerings.contains(&offering.id);
    }
    actor.profile().kind == Kind::Staff
        && [
            "ENROLLMENT_READ",
            "STUDENT_READ",
            "GRADE_MANAGE",
            "ATTENDANCE_RECORD",
        ]
        .into_iter()
        .any(|key| actor.offering_access(key, class, offering, None))
}
pub fn rows(repo: &impl Selections, session: &Session) -> Result<Vec<Participation>> {
    let actor = &session.actor;
    let guardian = actor.profile().kind == Kind::Guardian;
    let classes = repo.classes()?;
    let offerings = repo.program(actor.year())?.offerings;
    let mut ids = vec![];
    if guardian {
        let guardian_id = actor.require_guardian()?;
        for (e, _) in repo.placements(guardian_id)? {
            if actor.year().is_none_or(|y| *y == e.academic_year_id)
                && actor.require_child(&e.student_id).is_ok()
            {
                ids.extend(repo.selections(&e.id)?);
            }
        }
        return Ok(ids);
    }
    let allowed = offerings
        .into_iter()
        .filter(|o| classes.iter().any(|c| allowed(session, c, o)))
        .map(|o| o.id)
        .collect::<Vec<_>>();
    if allowed.is_empty()
        && actor.profile().kind != Kind::Teacher
        && !actor.school_grant("ENROLLMENT_READ")
        && !actor.school_grant("STUDENT_READ")
    {
        return Err(Error::Forbidden);
    }
    Ok(repo
        .offering_selections(&allowed)?
        .into_iter()
        .map(|(_, row)| row)
        .collect())
}
pub struct StudentSubjects {
    pub placements: Vec<Enrollment>,
    pub offerings: Vec<(ClassSubject, String, bool)>,
    pub periods: Vec<Period>,
    pub enrollments: Vec<Participation>,
}
pub fn student(
    repo: &impl Selections,
    session: &Session,
    id: &StudentId,
    year: Option<&YearId>,
) -> Result<StudentSubjects> {
    let actor = &session.actor;
    let p = actor.profile();
    if year.zip(actor.year()).is_some_and(|(a, b)| a != b)
        || repo.student(id)?.school_id != p.school_id
    {
        return Err(Error::Forbidden);
    }
    let family = p.kind == Kind::Guardian;
    if family {
        actor.require_child(id)?;
        if repo.relationship(&p.actor_id, id)?.is_none() {
            return Err(Error::Forbidden);
        }
    }
    let program = repo.program(year.or(actor.year()))?;
    let classes = repo.classes()?;
    let mut placements = repo.history(id)?;
    placements.retain(|e| {
        e.student_id == *id
            && year
                .or(actor.year())
                .is_none_or(|y| *y == e.academic_year_id)
            && classes.iter().any(|c| {
                c.id == e.class_group_id
                    && c.academic_year_id == e.academic_year_id
                    && c.school_id == p.school_id
                    && (family
                        || p.kind == Kind::Staff
                            && [
                                "ENROLLMENT_READ",
                                "STUDENT_READ",
                                "GRADE_MANAGE",
                                "ATTENDANCE_RECORD",
                            ]
                            .iter()
                            .any(|key| actor.class_access(key, c))
                        || program.offerings.iter().any(|o| allowed(session, c, o)))
            })
    });
    if placements.is_empty()
        && !family
        && !actor.school_grant("ENROLLMENT_READ")
        && !actor.school_grant("STUDENT_READ")
    {
        return Err(Error::Forbidden);
    }
    let mut offerings = vec![];
    for o in &program.offerings {
        if !placements
            .iter()
            .any(|e| e.class_group_id == o.class_group_id)
        {
            continue;
        }
        let c = classes
            .iter()
            .find(|c| c.id == o.class_group_id)
            .ok_or(Error::Forbidden)?;
        if !family && !allowed(session, c, o) {
            continue;
        }
        let (_, s) = subject(&program, c, &o.id)?;
        offerings.push((o.clone(), s.name.clone(), s.is_optional));
    }
    let mut enrollments = vec![];
    for e in &placements {
        enrollments.extend(repo.selections(&e.id)?.into_iter().filter(|row| {
            row.deleted_at.is_none()
                && offerings
                    .iter()
                    .any(|(o, _, _)| row.class_subject_id == o.id)
        }));
    }
    let periods = repo
        .periods()?
        .into_iter()
        .filter(|period| {
            period.school_id == p.school_id
                && placements
                    .iter()
                    .any(|e| period.academic_year_id == e.academic_year_id)
        })
        .collect();
    Ok(StudentSubjects {
        enrollments,
        periods,
        offerings,
        placements,
    })
}
pub struct Roster {
    pub revision: u32,
    pub periods: Vec<Period>,
    pub students: Vec<Student>,
    pub enrollments: Vec<Participation>,
    pub available: bool,
}
pub fn roster(
    repo: &impl Selections,
    session: &Session,
    id: &OfferingId,
    at: Instant,
    now: Instant,
) -> Result<Roster> {
    let actor = &session.actor;
    let program = repo.program(actor.year())?;
    let offering = program
        .offerings
        .iter()
        .find(|o| o.id == *id)
        .ok_or(Error::Forbidden)?;
    let class = repo.class(&offering.class_group_id)?;
    if !allowed(session, &class, offering) {
        return Err(Error::Forbidden);
    }
    let periods = repo
        .periods()?
        .into_iter()
        .filter(|p| p.school_id == class.school_id && p.academic_year_id == class.academic_year_id)
        .collect();
    let available = at >= today(now, &repo.school_info()?.time_zone)?;
    let mut out = Roster {
        revision: offering.participation_revision,
        periods,
        students: vec![],
        enrollments: vec![],
        available,
    };
    if available {
        let ids = repo.participants(&class.id, at, Some(id))?;
        out.students = repo.students(&ids)?;
        out.enrollments = repo
            .offering_selections(std::slice::from_ref(id))?
            .into_iter()
            .filter(|(e, p)| e.class_group_id == class.id && p.effective_at(at))
            .map(|(_, row)| row)
            .collect();
    }
    Ok(out)
}
