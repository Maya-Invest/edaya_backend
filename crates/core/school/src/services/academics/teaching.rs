use crate::domain::access::authorization::Actor;
use crate::domain::{academics::teaching::*, *};
use crate::ports::academics::{TeachingReads, TeachingWrites};
use crate::{ports::read_models::StaffCatalog, services::Session};

pub struct Context {
    pub teacher: Teacher,
    pub rows: Vec<Assignment>,
    pub homerooms: Vec<ClassId>,
    pub classes: Vec<ClassId>,
    pub offerings: Vec<OfferingId>,
}

pub fn context(
    repo: &impl crate::ports::access::Profiles,
    actor: &mut Actor,
    now: Instant,
) -> Result<Context> {
    let year = actor.year();
    let p = actor.profile();
    let teacher = repo
        .teachers(Some(&p.actor_id))?
        .pop()
        .ok_or(Error::Forbidden)?;
    let rows = repo.assignments(Some(&p.actor_id), year)?;
    let mut homerooms = Vec::new();
    let mut offerings = Vec::new();
    for row in &rows {
        if row.teacher_id != p.actor_id || year.is_some_and(|y| y != &row.academic_year_id) {
            return Err(Error::Forbidden);
        }
        if year.is_none() || !row.effective(now) {
            continue;
        }
        match &row.teaching {
            Teaching::Homeroom { class_group_id } if homerooms.contains(class_group_id) => (),
            Teaching::Subject { class_subject_id } if offerings.contains(class_subject_id) => (),
            Teaching::Homeroom { class_group_id } => homerooms.push(class_group_id.clone()),
            Teaching::Subject { class_subject_id } => offerings.push(class_subject_id.clone()),
        }
    }
    let mut classes = homerooms.clone();
    if !homerooms.is_empty() {
        let known = repo.classes()?;
        if homerooms.iter().any(|id| {
            !known.iter().any(|c| {
                c.id == *id && c.school_id == p.school_id && Some(&c.academic_year_id) == year
            })
        }) {
            return Err(Error::Forbidden);
        }
    }
    let mut targets = if offerings.is_empty() {
        vec![]
    } else {
        repo.teacher_offerings(&offerings)?
    };
    targets.sort_by_key(|s| offerings.iter().position(|id| id == &s.offering));
    if targets.len() != offerings.len() {
        return Err(Error::Forbidden);
    }
    for (target, id) in targets.iter().zip(&offerings) {
        if &target.offering != id || year != Some(&target.year) {
            return Err(Error::Forbidden);
        }
        if !classes.contains(&target.class) {
            classes.push(target.class.clone());
        }
    }
    actor.bind_teacher(&teacher, &homerooms, targets)?;
    Ok(Context {
        teacher,
        rows,
        homerooms,
        classes,
        offerings,
    })
}
fn staff_access(actor: &Actor) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant("STAFF_READ") && !actor.school_grant("ACCESS_CONTROL_READ") {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub fn teachers(repo: &impl TeachingReads, session: &Session) -> Result<Vec<Teacher>> {
    if let Some(c) = &session.teaching {
        return Ok(vec![c.teacher.clone()]);
    }
    staff_access(&session.actor)?;
    let rows = repo.teachers(None)?;
    if rows
        .iter()
        .any(|t| t.school_id != session.actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(rows)
}
pub fn assignments(repo: &impl TeachingReads, session: &Session) -> Result<Vec<Assignment>> {
    if let Some(c) = &session.teaching {
        return Ok(c.rows.clone());
    }
    staff_access(&session.actor)?;
    repo.assignments(None, session.actor.year())
}
fn visible_program(
    repo: &(impl TeachingReads + StaffCatalog),
    session: &Session,
    assigned_only: bool,
) -> Result<Program> {
    let actor = &session.actor;
    let mut program = repo.program(actor.year())?;
    let classes = repo.classes()?;
    program.subjects.retain(|s| {
        s.school_id == actor.profile().school_id
            && actor.year().is_none_or(|y| y == &s.academic_year_id)
    });
    let program_access = |class: &Class| {
        [
            "ACADEMIC_PROGRAM_READ",
            "GRADE_MANAGE",
            "ATTENDANCE_RECORD",
            "CLASS_LOGBOOK_READ",
            "CLASS_LOGBOOK_MANAGE",
            "DISCIPLINE_CREATE",
        ]
        .into_iter()
        .any(|key| actor.class_access(key, class))
    };
    if session.teaching.is_none() {
        actor.require_staff(&actor.profile().school_id)?;
        if !actor.school_grant("ACADEMIC_PROGRAM_READ") && !classes.iter().any(program_access) {
            return Err(Error::Forbidden);
        }
    } else if actor.year().is_none() {
        return Err(Error::Forbidden);
    }
    program.offerings.retain(|row| {
        let Some(class) = classes.iter().find(|c| c.id == row.class_group_id) else {
            return false;
        };
        if class.school_id != actor.profile().school_id
            || !program.subjects.iter().any(|s| {
                s.id == row.subject_id
                    && s.grade_level_id == class.grade_level_id
                    && s.academic_year_id == class.academic_year_id
            })
        {
            return false;
        }
        if let Some(c) = &session.teaching {
            c.offerings.contains(&row.id)
                || !assigned_only && c.homerooms.contains(&row.class_group_id)
        } else {
            program_access(class)
        }
    });
    program.subjects.retain(|s| {
        actor.school_for_year("ACADEMIC_PROGRAM_READ", &s.academic_year_id)
            && session.teaching.is_none()
            || program.offerings.iter().any(|row| row.subject_id == s.id)
    });
    Ok(program)
}
pub fn program(repo: &(impl TeachingReads + StaffCatalog), session: &Session) -> Result<Program> {
    visible_program(repo, session, false)
}
/// Entity catalog for people entitled to see course descriptions. Guardians
/// only see the current offerings of a linked child's active placement.
pub fn catalog_program(
    repo: &(impl crate::ports::people::Families + StaffCatalog),
    session: &Session,
) -> Result<Program> {
    let actor = &session.actor;
    if actor.profile().kind != Kind::Guardian {
        return program(repo, session);
    }
    let classes = crate::services::people::family::enrolled_classes(repo, actor)?;
    let mut program = repo.program(actor.year())?;
    program.offerings.retain(|o| {
        o.is_offered
            && classes.iter().any(|c| {
                c.id == o.class_group_id
                    && program.subjects.iter().any(|s| {
                        s.id == o.subject_id
                            && s.school_id == c.school_id
                            && s.academic_year_id == c.academic_year_id
                            && s.grade_level_id == c.grade_level_id
                    })
            })
    });
    program
        .subjects
        .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    Ok(program)
}
pub struct AssignmentCatalog<'a> {
    pub assignments: &'a [Assignment],
    pub classes: Vec<Class>,
    pub program: Program,
}
pub fn catalog<'a>(
    repo: &(impl TeachingReads + StaffCatalog),
    session: &'a Session,
    year: &YearId,
) -> Result<AssignmentCatalog<'a>> {
    let context = session.teaching.as_ref().ok_or(Error::Forbidden)?;
    if session.actor.year() != Some(year) {
        return Err(Error::Forbidden);
    }
    let classes = repo
        .classes()?
        .into_iter()
        .filter(|c| {
            c.school_id == session.actor.profile().school_id
                && c.academic_year_id == *year
                && context.classes.contains(&c.id)
        })
        .collect();
    Ok(AssignmentCatalog {
        assignments: &context.rows,
        classes,
        program: visible_program(repo, session, true)?,
    })
}
use std::collections::BTreeMap;

fn manage(actor: &Actor) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant("ACCESS_CONTROL_MANAGE") {
        return Err(Error::Forbidden);
    }
    Ok(())
}
fn require_teacher(repo: &impl TeachingReads, actor: &Actor, id: &ActorId) -> Result<Teacher> {
    manage(actor)?;
    let row = repo.teachers(Some(id))?.pop().ok_or(Error::Forbidden)?;
    actor.require_staff(&row.school_id)?;
    Ok(row)
}
pub fn edit(
    repo: &impl crate::ports::documents::Files,
    actor: &Actor,
    patch: TeacherEdit,
) -> Result<Teacher> {
    let current = require_teacher(repo, actor, &patch.teacher_id)?;
    let before = current.photo_url.clone();
    let row = current.edit(patch)?;
    crate::services::documents::files::validate_photo(
        repo,
        "teacher",
        &row.id,
        before,
        &row.photo_url,
    )?;
    repo.update_teacher(&row)?;
    Ok(row)
}
pub fn edit_self(
    repo: &impl TeachingWrites,
    session: &Session,
    patch: OwnTeacherEdit,
) -> Result<Teacher> {
    let current = &session.teaching.as_ref().ok_or(Error::Forbidden)?.teacher;
    let row = current.clone().edit_own(patch)?;
    repo.update_teacher(&row)?;
    Ok(row)
}
pub fn status(
    repo: &impl TeachingWrites,
    actor: &Actor,
    id: &ActorId,
    active: bool,
) -> Result<Teacher> {
    let mut row = require_teacher(repo, actor, id)?;
    row.is_active = active;
    repo.update_teacher(&row)?;
    Ok(row)
}
pub fn remove(repo: &impl TeachingWrites, actor: &Actor, id: &ActorId) -> Result<()> {
    require_teacher(repo, actor, id)?;
    if repo.teacher_profile_dependency(id)?
        || repo.incident_dependency(id)?
        || !repo.assignments(Some(id), None)?.is_empty()
    {
        return Err(Error::Conflict(
            "TEACHER_HAS_DEPENDENCIES",
            format!("Cannot delete teacher {id}: dependent records still exist"),
        ));
    }
    repo.delete_teacher(id)
}
pub fn assign(
    repo: &(impl TeachingWrites + StaffCatalog),
    actor: &Actor,
    cmd: AssignTeacher,
    now: Instant,
) -> Result<Assignment> {
    manage(actor)?;
    let old = repo.assignment(cmd.id.trim())?;
    if let Some(previous) = &old
        && actor
            .year()
            .is_some_and(|y| y != &previous.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    // The staff form submits the selected class alongside its offering.
    // Resolve the actual class through the school catalog before saving.
    let requested_class = cmd.class_group_id.clone();
    let row = cmd.resolve(old, now)?;
    if actor.year().is_some_and(|y| y != &row.academic_year_id) {
        return Err(Error::Forbidden);
    }
    let teacher = repo.teachers(Some(&row.teacher_id))?.pop().ok_or_else(|| {
        Error::Conflict(
            "TEACHER_NOT_FOUND",
            format!("Teacher {} not found", row.teacher_id),
        )
    })?;
    actor.require_staff(&teacher.school_id)?;
    if !repo.has_year(&row.academic_year_id)? {
        return Err(Error::Conflict(
            "ACADEMIC_YEAR_NOT_FOUND",
            format!("Academic year {} not found in school", row.academic_year_id),
        ));
    }
    let class = match &row.teaching {
        Teaching::Homeroom { class_group_id } => class_group_id.clone(),
        Teaching::Subject { class_subject_id } => {
            repo.teacher_offerings(std::slice::from_ref(class_subject_id))?
                .pop()
                .ok_or_else(|| {
                    Error::Conflict(
                        "CLASS_SUBJECT_NOT_FOUND",
                        format!("Class subject {class_subject_id} not found"),
                    )
                })?
                .class
        }
    };
    if requested_class.as_ref().is_some_and(|id| id != &class) {
        return Err(Error::Invalid("Class subject belongs to a different class"));
    }
    if !repo.classes()?.iter().any(|c| {
        c.id == class
            && c.academic_year_id == row.academic_year_id
            && c.school_id == teacher.school_id
    }) {
        return Err(Error::Conflict(
            "CLASS_GROUP_NOT_FOUND",
            format!("Class group {class} not found in school/year"),
        ));
    }
    repo.save_assignment(&row)?;
    Ok(row)
}
pub fn remove_assignment(repo: &impl TeachingWrites, actor: &Actor, id: &str) -> Result<()> {
    manage(actor)?;
    let row = repo.assignment(id)?.ok_or(Error::Forbidden)?;
    if actor.year().is_some_and(|y| y != &row.academic_year_id) {
        return Err(Error::Forbidden);
    }
    require_teacher(repo, actor, &row.teacher_id)?;
    repo.delete_assignment(id)
}

pub struct TeacherPage {
    pub teachers: Vec<Teacher>,
    pub total: usize,
    pub assignment_counts: BTreeMap<String, u32>,
}
pub fn directory(
    repo: &(impl TeachingReads + StaffCatalog),
    session: &Session,
    q: TeacherQuery,
) -> Result<TeacherPage> {
    let actor = &session.actor;
    staff_access(actor)?;
    let member =
        crate::services::read_models::shell::member(repo, actor, &actor.profile().actor_id)?;
    if member.account_kind != "human" || !member.is_active {
        return Err(Error::Forbidden);
    }
    if q.q.encode_utf16().count() > 240 || q.limit.is_some_and(|n| !(1..=100).contains(&n)) {
        return Err(Error::Invalid("Invalid teacher directory query"));
    }
    let words = crate::domain::read_models::directory::words(&q.q);
    let mut items = teachers(repo, session)?;
    items.retain(|t| {
        let status = match q.status {
            Activity::All => true,
            Activity::Active => t.is_active,
            Activity::Inactive => !t.is_active,
        };
        status
            && crate::domain::read_models::directory::found(
                &words,
                &format!(
                    "{} {} {} {} {}",
                    t.first_name,
                    t.last_name,
                    t.email.as_deref().unwrap_or(""),
                    t.phone.as_deref().unwrap_or(""),
                    t.identifier.as_deref().unwrap_or("")
                ),
            )
    });
    let mut counts = BTreeMap::<String, u32>::new();
    if let Some(year) = actor.year() {
        for row in repo
            .assignments(None, Some(year))?
            .into_iter()
            .filter(|r| r.status == AssignmentStatus::Active)
        {
            *counts.entry(row.teacher_id.to_string()).or_default() += 1;
        }
    }
    let count = |t: &Teacher| counts.get(t.id.as_str()).copied().unwrap_or(0);
    let name = |t: &Teacher| format!("{} {}", t.first_name, t.last_name).to_lowercase();
    items.sort_by(|a, b| {
        let key = match q.sort {
            TeacherSort::Roster => {
                return (&a.last_name, &a.first_name, a.id.as_str()).cmp(&(
                    &b.last_name,
                    &b.first_name,
                    b.id.as_str(),
                ));
            }
            TeacherSort::Assignments => count(a).cmp(&count(b)),
            TeacherSort::Status => b.is_active.cmp(&a.is_active),
            TeacherSort::Name => name(a).cmp(&name(b)),
        };
        let key = if q.sort_dir == crate::domain::read_models::directory::Direction::Desc {
            key.reverse()
        } else {
            key
        };
        key.then_with(|| name(a).cmp(&name(b)))
            .then_with(|| a.id.as_str().cmp(b.id.as_str()))
    });
    let total = items.len();
    let teachers: Vec<_> = items
        .into_iter()
        .skip(q.offset.unwrap_or(0) as usize)
        .take(q.limit.unwrap_or(50) as usize)
        .collect();
    let assignment_counts = if actor.year().is_some() {
        teachers
            .iter()
            .map(|t| (t.id.to_string(), count(t)))
            .collect()
    } else {
        BTreeMap::new()
    };
    Ok(TeacherPage {
        teachers,
        total,
        assignment_counts,
    })
}

/// Resolve an offering's class for display without turning the assignment
/// into a homeroom grant. Ignore stale references across academic years.
pub fn assignment_classes(
    repo: &impl TeachingReads,
    items: Vec<Assignment>,
) -> Result<Vec<(Assignment, Option<ClassId>)>> {
    let offerings = items
        .iter()
        .filter_map(|a| match &a.teaching {
            Teaching::Subject { class_subject_id } => Some(class_subject_id.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if offerings.is_empty() {
        return Ok(items.into_iter().map(|a| (a, None)).collect());
    }
    let classes = repo
        .teacher_offerings(&offerings)?
        .into_iter()
        .map(|o| (o.offering, (o.year, o.class)))
        .collect::<std::collections::HashMap<_, _>>();
    Ok(items
        .into_iter()
        .map(|a| {
            let class = match &a.teaching {
                Teaching::Subject { class_subject_id } => classes
                    .get(class_subject_id)
                    .filter(|(year, _)| year == &a.academic_year_id)
                    .map(|(_, class)| class.clone()),
                _ => None,
            };
            (a, class)
        })
        .collect())
}
