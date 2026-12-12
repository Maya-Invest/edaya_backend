use crate::{family::Catalog, placement::Placements};
use edaya_domain::{participation::*, *};

pub trait Subjects: Catalog + Placements {
    fn offerings(&self, class: &ClassId) -> Result<Vec<Offering>>;
    fn selections(&self, enrollment: &EnrollmentId) -> Result<Vec<Participation>>;
    fn save_selection(&self, selection: &Participation) -> Result<()>;
    fn next_selection_id(&self) -> String;
}

pub struct Carry {
    subject: AcademicSubjectId,
    choice: Participation,
}

fn offerings(repo: &impl Subjects, class: &Class) -> Result<Vec<Offering>> {
    let offered = repo.offerings(&class.id)?;
    if offered.iter().any(|o| {
        o.school_id != class.school_id
            || o.academic_year_id != class.academic_year_id
            || o.grade_level_id != class.grade_level_id
    }) {
        return Err(Error::Forbidden);
    }
    Ok(offered)
}

pub fn transfer_choices(
    repo: &impl Subjects,
    from: &Class,
    to: &Class,
    cmd: &Transfer,
) -> Result<Vec<Carry>> {
    let old = offerings(repo, from)?;
    let next = offerings(repo, to)?;
    let mut unsupported = vec![];
    let mut carried = vec![];
    for choice in repo
        .selections(&cmd.enrollment_id)?
        .into_iter()
        .filter(|s| s.overlaps(cmd.effective_at))
    {
        let subject = old
            .iter()
            .find(|o| o.id == choice.class_subject_id)
            .ok_or(Error::Storage)?;
        if !subject.is_optional {
            continue;
        }
        if from.academic_year_id == to.academic_year_id
            && next
                .iter()
                .any(|n| n.subject_id == subject.subject_id && n.is_offered)
        {
            carried.push(Carry {
                subject: subject.subject_id.clone(),
                choice,
            });
        } else {
            unsupported.push(Dropped {
                subject_id: subject.subject_id.clone(),
                subject_name: subject.name.clone(),
                enrollment_id: choice.id,
            });
        }
    }
    if unsupported
        .iter()
        .any(|u| !cmd.acknowledged_dropped_subject_ids.contains(&u.subject_id))
    {
        return Err(Error::DroppedSubjects(unsupported));
    }
    Ok(carried)
}
pub fn admit(
    repo: &impl Subjects,
    class: &Class,
    placement: &Enrollment,
    carry: &[Carry],
    now: Instant,
) -> Result<()> {
    repo.insert(placement)?;
    let offers = offerings(repo, class)?;
    if offers.is_empty() {
        return Ok(());
    }
    let school = repo.school_info()?;
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.id == class.academic_year_id)
        .ok_or(Error::Forbidden)?;
    if school.id != year.school_id || school.id != class.school_id {
        return Err(Error::Forbidden);
    }
    let bounds = (
        day_start(year.start_date, &school.time_zone, false)?,
        day_start(year.end_date, &school.time_zone, true)?,
    );
    for o in offers.iter().filter(|o| o.is_offered) {
        let add = |previous| -> Result<()> {
            if let Some(row) = Participation::admit(
                repo.next_selection_id(),
                placement,
                o,
                bounds,
                previous,
                now,
            ) {
                repo.save_selection(&row)?;
            }
            Ok(())
        };
        if o.is_optional {
            for prior in carry.iter().filter(|c| c.subject == o.subject_id) {
                add(Some(&prior.choice))?
            }
        } else {
            add(None)?
        }
    }
    Ok(())
}
pub fn close(
    repo: &impl Subjects,
    closed: &Enrollment,
    at: Instant,
    actor: &ActorId,
    now: Instant,
) -> Result<()> {
    repo.update(closed)?;
    for mut row in repo
        .selections(&closed.id)?
        .into_iter()
        .filter(|s| s.deleted_at.is_none())
    {
        row.close(at, actor, now)?;
        repo.save_selection(&row)?;
    }
    Ok(())
}
use crate::{
    Session,
    calendar::{Calendar, LessonScope},
};
use edaya_authorization::Actor;
use edaya_domain::{
    catalog::Period,
    teaching::{ClassSubject, Program},
};
pub trait Selections: Subjects + Calendar {
    fn selection_result(&self, p: &Profile, cmd: &Manage) -> Result<Option<Outcome>>;
    fn commit_selection(&self, p: &Profile, cmd: &Manage, outcome: &Outcome) -> Result<()>;
    fn erase_selection(&self, row: &Participation) -> Result<()>;
    fn offering_selections(&self, ids: &[OfferingId]) -> Result<Vec<(Enrollment, Participation)>>;
    fn selection_dependencies(&self, offering: &OfferingId, student: &StudentId) -> Result<bool>;
    fn draft_times(&self, offering: &OfferingId) -> Result<Vec<(String, Instant)>>;
    fn invalidate_draft(&self, id: &str) -> Result<()>;
}
pub(crate) fn withdraw(
    repo: &impl Selections,
    row: &Participation,
    student: &StudentId,
    actor: &ActorId,
    at: Instant,
) -> Result<()> {
    if repo.selection_dependencies(&row.class_subject_id, student)? {
        let mut removed = row.clone();
        removed.deleted_by = Some(actor.clone());
        removed.deleted_at = Some(at);
        removed.revision = removed.revision.checked_add(1).ok_or(Error::Storage)?;
        repo.save_selection(&removed)
    } else {
        repo.erase_selection(row)
    }
}
pub(crate) fn invalidate(
    repo: &impl Selections,
    class: &Class,
    offering: &OfferingId,
    old: Option<&Participation>,
    next: Option<&Participation>,
    now: Instant,
) -> Result<()> {
    let changed = |at| {
        old.is_some_and(|row| row.effective_at(at)) != next.is_some_and(|row| row.effective_at(at))
    };
    for (id, at) in repo.draft_times(offering)? {
        if changed(at) {
            repo.invalidate_draft(&id)?;
        }
    }
    let scope = LessonScope {
        classes: vec![],
        subjects: vec![offering.clone()],
        lessons: vec![],
    };
    for lesson in repo
        .sessions(&scope, None)?
        .into_iter()
        .filter(|l| changed(l.starts_at))
    {
        if lesson.class_group_id != class.id || lesson.school_id != class.school_id {
            return Err(Error::Storage);
        }
        let occ = attendance::Occurrence::Lesson {
            lesson_session_id: lesson.id.clone(),
        };
        let mut sheet = match repo.sheet(&occ.key()?)? {
            Some(row) if row.submitted() => continue,
            Some(row) => row,
            None => attendance::Sheet::fresh(class, &occ, lesson.starts_at, now)?,
        };
        sheet.version = sheet.version.checked_add(1).ok_or(Error::Storage)?;
        repo.save_session(&lesson, Some(&sheet))?;
    }
    Ok(())
}
fn subject<'a>(
    program: &'a Program,
    class: &Class,
    id: &OfferingId,
) -> Result<(&'a ClassSubject, &'a teaching::Subject)> {
    let offering = program
        .offerings
        .iter()
        .find(|o| o.class_group_id == class.id && o.id == *id)
        .ok_or(Error::Forbidden)?;
    let subject = program
        .subjects
        .iter()
        .find(|s| {
            s.id == offering.subject_id
                && s.school_id == class.school_id
                && s.grade_level_id == class.grade_level_id
                && s.academic_year_id == class.academic_year_id
        })
        .ok_or(Error::Forbidden)?;
    Ok((offering, subject))
}
pub fn manage(
    repo: &impl Selections,
    actor: &Actor,
    mut cmd: Manage,
    now: Instant,
) -> Result<Outcome> {
    cmd.clean()?;
    let profile = actor.profile();
    actor.require_staff(&profile.school_id)?;
    let school = repo.school_info()?;
    if school.id != profile.school_id {
        return Err(Error::Forbidden);
    }
    let program = repo.program(actor.year())?;
    let mut authorized = vec![];
    for op in &cmd.operations {
        let (placement, student, class) =
            crate::placement::managed(repo, actor, &op.student_class_enrollment_id)?;
        let (offering, subject) = subject(&program, &class, &op.class_subject_id)?;
        authorized.push((op, placement, student, class, offering, subject))
    }
    if let Some(saved) = repo.selection_result(profile, &cmd)? {
        return Ok(saved);
    }
    let mut keys = std::collections::HashSet::new();
    for op in &cmd.operations {
        if !keys.insert((&op.student_class_enrollment_id, &op.class_subject_id)) {
            return Err(Error::Conflict(
                "DUPLICATE_SUBJECT_ENROLLMENT_OPERATION",
                "Only one selection per placement and subject is allowed in a batch".into(),
            ));
        }
    }
    let mut outcome = Outcome::default();
    for (_, _, _, _, o, _) in &authorized {
        if cmd.expected_revisions.get(o.id.as_str()) != Some(&o.participation_revision) {
            return Err(Error::Conflict(
                "SUBJECT_PARTICIPATION_REVISION_CONFLICT",
                "The subject roster changed. Reload before retrying".into(),
            ));
        }
        outcome
            .revisions
            .insert(o.id.to_string(), o.participation_revision);
    }
    let calendar = repo.periods()?;
    let years = repo.school_years()?;
    for (op, placement, student, class, offering, s) in authorized {
        if !s.is_optional {
            return Err(Error::Conflict(
                "COMPULSORY_SUBJECT_MANAGED",
                "Compulsory subject participation is managed automatically".into(),
            ));
        }
        let year = years
            .iter()
            .find(|y| y.id == placement.academic_year_id && y.school_id == school.id)
            .ok_or(Error::Forbidden)?;
        let context = SelectionWindow {
            placement: &placement,
            year,
            offering,
            periods: &calendar,
            zone: &school.time_zone,
        };
        let old = repo
            .selections(&placement.id)?
            .into_iter()
            .find(|p| p.class_subject_id == offering.id && p.deleted_at.is_none());
        let decision = context.decide(&op.selection, old.as_ref(), now, || {
            repo.next_selection_id()
        })?;
        let next = match decision {
            SelectionDecision::Retain => {
                outcome.enrollment_ids.push(old.ok_or(Error::Storage)?.id);
                continue;
            }
            SelectionDecision::Withdraw => {
                let Some(row) = &old else { continue };
                withdraw(repo, row, &student.id, &profile.actor_id, now)?;
                outcome.enrollment_ids.push(row.id.clone());
                None
            }
            SelectionDecision::Select(row) => {
                repo.save_selection(&row)?;
                outcome.enrollment_ids.push(row.id.clone());
                Some(row)
            }
        };
        let revision = outcome
            .revisions
            .get_mut(offering.id.as_str())
            .ok_or(Error::Storage)?;
        *revision = revision.checked_add(1).ok_or(Error::Storage)?;
        invalidate(repo, &class, &offering.id, old.as_ref(), next.as_ref(), now)?;
    }
    repo.commit_selection(profile, &cmd, &outcome)?;
    Ok(outcome)
}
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
