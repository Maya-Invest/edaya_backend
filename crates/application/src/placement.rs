//! The caller supplies repositories bound to the same school transaction as
//! profile selection. There is no database or runtime handle in the use case.
use crate::{
    participation::{self, Subjects},
    people::Registry,
    records,
};
use edaya_authorization::Actor;
use edaya_domain::*;

pub trait Placements {
    fn class(&self, id: &ClassId) -> Result<Class>;
    fn student(&self, id: &StudentId) -> Result<Student>;
    fn enrollment(&self, id: &EnrollmentId) -> Result<Option<Enrollment>>;
    fn history(&self, student: &StudentId) -> Result<Vec<Enrollment>>;
    fn occupancy(&self, class: &ClassId) -> Result<u32>;
    fn insert(&self, enrollment: &Enrollment) -> Result<()>;
    fn update(&self, enrollment: &Enrollment) -> Result<()>;
}
pub trait Rosters {
    fn roster_class(&self, id: &ClassId) -> Result<Class>;
    fn active_students(&self, id: &ClassId) -> Result<Vec<Student>>;
}

fn next_index(rows: &[Enrollment]) -> Result<u32> {
    rows.iter()
        .map(|e| e.enrollment_index)
        .max()
        .unwrap_or_default()
        .checked_add(1)
        .ok_or(Error::Storage)
}
fn unused(repo: &impl Placements, id: &EnrollmentId) -> Result<()> {
    if repo.enrollment(id)?.is_some() {
        return Err(Error::Conflict(
            "ENROLLMENT_ID_ALREADY_EXISTS",
            format!("Enrollment id {id} already exists"),
        ));
    }
    Ok(())
}

pub fn enroll(
    repo: &impl Subjects,
    actor: &Actor,
    input: Enroll,
    now: Instant,
) -> Result<Enrollment> {
    let student = repo.student(&input.student_id)?;
    let class = repo.class(&input.class_group_id)?;
    let history = repo.history(&student.id)?;
    let active = history.iter().find(|row| row.active());
    let current = active
        .map(|row| repo.class(&row.class_group_id))
        .transpose()?;
    actor.manage(&student, current.as_ref(), &class)?;
    student.check_active()?;
    if let Some(row) = active {
        if row.class_group_id != class.id {
            return Err(Error::Conflict(
                "STUDENT_ALREADY_ENROLLED",
                format!(
                    "Student {} already has an active class enrollment",
                    student.id
                ),
            ));
        }
        return Ok(row.clone());
    }
    unused(repo, &input.id)?;
    class.check_capacity(repo.occupancy(&class.id)?)?;
    let created = input.created_at.unwrap_or(now);
    let row = Enrollment::start(
        input.id,
        student.id,
        &class,
        next_index(&history)?,
        input.enrolled_at.unwrap_or(created),
        created,
    )?;
    participation::admit(repo, &class, &row, &[], now)?;
    Ok(row)
}

pub fn promote(
    repo: &impl Subjects,
    actor: &Actor,
    input: Promotion,
    now: Instant,
) -> Result<Enrollment> {
    let existing = repo
        .enrollment(&input.enrollment_id)?
        .ok_or(Error::Forbidden)?;
    let student = repo.student(&existing.student_id)?;
    let from = repo.class(&existing.class_group_id)?;
    let to = repo.class(&input.next_class_group_id)?;
    actor.manage(&student, Some(&from), &to)?;
    existing.ensure_active()?;
    student.check_active()?;
    let index = next_index(&repo.history(&student.id)?)?;
    let effective_at = input.effective_at;
    let (closed, next) =
        existing.promote(&from, &to, input, &actor.profile().actor_id, index, now)?;
    unused(repo, &next.id)?;
    to.check_capacity(repo.occupancy(&to.id)?)?;
    participation::close(repo, &closed, effective_at, &actor.profile().actor_id, now)?;
    participation::admit(repo, &to, &next, &[], now)?;
    Ok(next)
}

pub fn roster(
    repo: &impl Rosters,
    actor: &Actor,
    id: &ClassId,
    teacher_year: Option<&YearId>,
) -> Result<(AttendanceMode, Vec<Student>)> {
    let class = repo.roster_class(id)?;
    actor.roster(&class, teacher_year)?;
    let students = repo.active_students(&class.id)?;
    if students.iter().any(|s| s.school_id != class.school_id) {
        return Err(Error::Forbidden);
    }
    Ok((class.attendance_mode, students))
}

pub(crate) fn managed(
    repo: &impl Placements,
    actor: &Actor,
    id: &EnrollmentId,
) -> Result<(Enrollment, Student, Class)> {
    let row = repo.enrollment(id)?.ok_or(Error::Forbidden)?;
    let class = repo.class(&row.class_group_id)?;
    let student = repo.student(&row.student_id)?;
    if row.academic_year_id != class.academic_year_id {
        return Err(Error::Forbidden);
    }
    actor.manage(&student, Some(&class), &class)?;
    Ok((row, student, class))
}
pub fn close(
    repo: &impl Subjects,
    actor: &Actor,
    cmd: CloseEnrollment,
    now: Instant,
) -> Result<Enrollment> {
    let (current, _, _) = managed(repo, actor, &cmd.enrollment_id)?;
    let at = cmd.ended_at.unwrap_or(now);
    let by = &actor.profile().actor_id;
    let closed = current.close(at, by.clone(), cmd.end_reason.into())?;
    participation::close(repo, &closed, at, by, now)?;
    Ok(closed)
}
pub fn decide(
    repo: &impl Placements,
    actor: &Actor,
    cmd: RecordDecision,
    now: Instant,
) -> Result<Enrollment> {
    let (current, _, _) = managed(repo, actor, &cmd.enrollment_id)?;
    let row = current.decide(
        cmd.decision,
        &actor.profile().actor_id,
        cmd.decided_at.unwrap_or(now),
        cmd.notes,
    )?;
    repo.update(&row)?;
    Ok(row)
}
pub fn graduate(
    repo: &(impl Subjects + Registry),
    actor: &Actor,
    cmd: Graduate,
    now: Instant,
) -> Result<Enrollment> {
    let (current, student, class) = managed(repo, actor, &cmd.enrollment_id)?;
    if !actor.class_access("STUDENT_MANAGE", &class) {
        return Err(Error::Forbidden);
    }
    let by = &actor.profile().actor_id;
    let row = current
        .close(
            cmd.effective_at,
            by.clone(),
            End::Completed { progression: None },
        )?
        .decide(
            Decision::Graduated,
            by,
            cmd.decided_at.unwrap_or(cmd.effective_at),
            cmd.notes,
        )?;
    let graduate = student.set_status("graduated".into())?;
    participation::close(repo, &row, cmd.effective_at, by, now)?;
    repo.update_student(&graduate)?;
    Ok(row)
}
pub fn transfer(
    repo: &impl Subjects,
    actor: &Actor,
    cmd: Transfer,
    now: Instant,
) -> Result<Enrollment> {
    let (current, student, from) = managed(repo, actor, &cmd.enrollment_id)?;
    current.ensure_active()?;
    let to = repo.class(&cmd.next_class_group_id)?;
    actor.manage(&student, Some(&from), &to)?;
    if to.id == from.id {
        return Err(Error::Conflict(
            "SUCCESSOR_ENROLLMENT_SAME_CLASS_GROUP",
            "A successor enrollment must target a different class group".into(),
        ));
    }
    if cmd.effective_at < current.enrolled_at {
        return Err(Error::Conflict(
            "TRANSFER_EFFECTIVE_BEFORE_ENROLLMENT",
            "Transfer date must not be before the current enrollment start date".into(),
        ));
    }
    let carry = participation::transfer_choices(repo, &from, &to, &cmd)?;
    student.check_active()?;
    let index = next_index(&repo.history(&student.id)?)?;
    let by = &actor.profile().actor_id;
    let closed = current.close(cmd.effective_at, by.clone(), End::Transferred)?;
    let next = closed.successor(&to, cmd.next_enrollment_id, index, now)?;
    unused(repo, &next.id)?;
    to.check_capacity(repo.occupancy(&to.id)?)?;
    participation::close(repo, &closed, cmd.effective_at, by, now)?;
    participation::admit(repo, &to, &next, &carry, now)?;
    Ok(next)
}
pub fn history(
    repo: &impl records::Reader,
    actor: &Actor,
    student: &StudentId,
) -> Result<(Vec<Enrollment>, Vec<Class>)> {
    actor.require_staff(&actor.profile().school_id)?;
    let query = records::Query {
        filter: records::Condition::Compare(
            "studentId",
            records::Comparison::Equal,
            student.to_string(),
        ),
        order: vec![],
        limit: u32::MAX,
        offset: 0,
        count: false,
    };
    let records::Records::Enrollments(rows) =
        records::read(repo, actor, records::Collection::Enrollments, query)?
    else {
        return Err(Error::Storage);
    };
    let mut classes = vec![];
    for class in repo.classes()? {
        if rows.iter().any(|row| row.class_group_id == class.id) {
            if !actor.class_visible(&class) {
                return Err(Error::Forbidden);
            }
            classes.push(class);
        }
    }
    Ok((rows, classes))
}
