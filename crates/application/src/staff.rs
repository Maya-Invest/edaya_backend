use crate::{
    Session,
    people::Registry,
    shell::{self, StaffCatalog},
    teaching::{self, TeachingReads},
};
use edaya_authorization::Actor;
use edaya_domain::{
    catalog::StaffMember,
    staff::{Assignment, Query, Sort},
    teaching::Program,
    *,
};

pub trait StaffReads: StaffCatalog + TeachingReads {
    fn authored_notes(&self, id: &ActorId) -> Result<bool>;
    fn incident_dependency(&self, id: &ActorId) -> Result<bool>;
    fn manual_grants(&self, staff: &ActorId, year: &YearId) -> Result<Vec<Grant>>;
    fn members(&self) -> Result<Vec<StaffMember>>;
    fn responsibilities(
        &self,
        staff: Option<&ActorId>,
        year: Option<&YearId>,
    ) -> Result<Vec<Assignment>>;
    fn assignment_class(&self, id: &ClassId) -> Result<Class>;
    fn assignment_assessment(&self, id: &str) -> Result<assessments::Sheet>;
    fn assignment_lesson(&self, id: &LessonId) -> Result<attendance::Lesson>;
}
pub trait StaffWrites: Registry {
    fn store_member(&self, row: &StaffMember) -> Result<()>;
    fn delete_member(&self, id: &ActorId) -> Result<()>;
    fn staff_assignment(&self, id: &str) -> Result<Option<Assignment>>;
    fn save_responsibility(&self, row: &Assignment) -> Result<()>;
    fn delete_responsibility(&self, id: &str) -> Result<()>;
}
fn human(repo: &impl StaffReads, school: &SchoolId, id: &ActorId) -> Result<StaffMember> {
    repo.staff(id)?
        .filter(|row| row.school_id == *school && row.account_kind == "human")
        .ok_or(Error::Forbidden)
}
fn resolve(repo: &impl StaffReads, school: &SchoolId, row: &Assignment) -> Result<(Class, Scope)> {
    let kind = row.target_kind()?;
    let (id, scope) = if let Some(id) = &row.class_group_id {
        (
            id.clone(),
            Scope::ClassGroup {
                class_group_id: id.clone(),
            },
        )
    } else if let Some(id) = &row.class_subject_id {
        let s = repo
            .teacher_offerings(std::slice::from_ref(id))?
            .pop()
            .ok_or(Error::Forbidden)?;
        (
            s.class.clone(),
            Scope::Subject {
                grade_level_id: s.grade,
                class_group_id: Some(s.class),
                subject_id: Some(s.subject.to_string()),
            },
        )
    } else if let Some(id) = &row.lesson_session_id {
        let lesson = repo.assignment_lesson(id)?;
        (
            lesson.class_group_id.clone(),
            Scope::LessonSession {
                lesson_session_id: id.clone(),
                class_group_id: lesson.class_group_id,
                class_subject_id: lesson.class_subject_id,
            },
        )
    } else if let Some(id) = &row.assessment_id {
        let a = repo.assignment_assessment(id)?;
        (
            a.class_group_id.clone(),
            Scope::Assessment {
                assessment_id: a.id,
                class_group_id: a.class_group_id,
                class_subject_id: a.class_subject_id,
            },
        )
    } else {
        return Err(Error::Forbidden);
    };
    let class = repo.assignment_class(&id)?;
    if class.school_id != *school || class.academic_year_id != row.academic_year_id {
        return Err(Error::Conflict(
            "STAFF_ASSIGNMENT_PLACEMENT_MISMATCH",
            "Staff assignment must remain in one school and academic year".into(),
        ));
    }
    for permission in &row.permissions {
        if !staff::permits(permission, kind) {
            return Err(Error::Conflict(
                "STAFF_ASSIGNMENT_SCOPE_MISMATCH",
                format!("Permission \"{permission}\" cannot be granted at \"{kind}\""),
            ));
        }
    }
    Ok((class, scope))
}
pub(crate) fn bind_grants(
    repo: &impl StaffReads,
    p: &mut Profile,
    selected: Option<&YearId>,
    assurance: Assurance,
) -> Result<()> {
    p.grants.retain(|g| g.source != "assignment");
    // The active human membership itself opens the workspace, even before
    // the school publishes its first academic year or assigns a role.
    if !p.grants.iter().any(|g| g.permission == "WORKSPACE_ACCESS") {
        p.grants.push(Grant {
            permission: "WORKSPACE_ACCESS".into(),
            source: "relationship".into(),
            scopes: vec![Scope::School],
            academic_year_id: None,
            starts_at: None,
            ends_at: None,
        });
    }
    let year = match selected {
        Some(y) => y.clone(),
        None => match repo
            .school_years()?
            .into_iter()
            .find(|y| y.school_id == p.school_id && y.status == "published")
        {
            Some(y) => y.id,
            None => return Ok(()),
        },
    };
    let manual = repo.manual_grants(&p.actor_id, &year)?;
    p.grants.extend(manual.into_iter().filter(|g| {
        g.source == "manual"
            && g.academic_year_id.as_ref() == Some(&year)
            && edaya_authorization::meets_assurance(&g.permission, assurance)
    }));
    for row in repo.responsibilities(Some(&p.actor_id), Some(&year))? {
        if row.permissions.is_empty() {
            continue;
        }
        if row.academic_year_id != year || row.staff_id != p.actor_id {
            return Err(Error::Forbidden);
        }
        let (_, scope) = resolve(repo, &p.school_id, &row)?;
        p.grants
            .extend(row.permissions.into_iter().map(|permission| Grant {
                permission,
                source: "assignment".into(),
                scopes: vec![scope.clone()],
                academic_year_id: Some(year.clone()),
                starts_at: None,
                ends_at: None,
            }));
    }
    Ok(())
}
fn manage(repo: &impl StaffReads, actor: &Actor, id: &ActorId) -> Result<StaffMember> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant("STAFF_MANAGE")
        || (*id != actor.profile().actor_id && !actor.school_grant("STAFF_READ"))
    {
        return Err(Error::Forbidden);
    }
    human(repo, &actor.profile().school_id, id)
}
pub fn edit(
    repo: &(impl StaffWrites + crate::files::Files),
    actor: &Actor,
    patch: staff::Edit,
) -> Result<StaffMember> {
    let current = manage(repo, actor, &patch.staff_id)?;
    let before = current.photo_url.clone();
    let row = current.edit(patch)?;
    crate::files::validate_photo(repo, "staff", &row.id, before, &row.photo_url)?;
    repo.store_member(&row)?;
    Ok(row)
}
pub fn status(
    repo: &impl StaffWrites,
    actor: &Actor,
    id: &ActorId,
    active: bool,
) -> Result<StaffMember> {
    let row = manage(repo, actor, id)?;
    if row.is_active && !active && *id == actor.profile().actor_id {
        return Err(Error::Forbidden);
    }
    let row = row.change_status(&repo.school_info()?, active)?;
    repo.store_member(&row)?;
    Ok(row)
}
pub fn remove(repo: &impl StaffWrites, actor: &Actor, id: &ActorId) -> Result<()> {
    let row = manage(repo, actor, id)?;
    let linked = repo.authored_notes(id)?
        || repo.incident_dependency(id)?
        || !repo.responsibilities(Some(id), None)?.is_empty()
        || repo
            .classes()?
            .iter()
            .any(|c| c.homeroom_staff_id.as_ref() == Some(id));
    row.removable(&repo.school_info()?, linked)?;
    repo.delete_member(id)
}
fn admin(repo: &impl StaffReads, actor: &Actor, row: &Assignment) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant("ACCESS_CONTROL_MANAGE")
        || actor.year().is_some_and(|y| *y != row.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    human(repo, &actor.profile().school_id, &row.staff_id)?;
    Ok(())
}
pub fn assign(
    repo: &impl StaffWrites,
    actor: &Actor,
    mut row: Assignment,
    target: Option<&str>,
    now: Instant,
) -> Result<Assignment> {
    row.normalize(target, now)?;
    admin(repo, actor, &row)?;
    if let Some(old) = repo.staff_assignment(&row.id)? {
        admin(repo, actor, &old)?
    }
    let (class, scope) = resolve(repo, &actor.profile().school_id, &row)?;
    actor.delegate_staff(&row, &class, &scope)?;
    repo.save_responsibility(&row)?;
    Ok(row)
}
pub fn unassign(repo: &impl StaffWrites, actor: &Actor, id: &str) -> Result<()> {
    let row = repo.staff_assignment(id)?.ok_or(Error::Forbidden)?;
    admin(repo, actor, &row)?;
    if row.staff_id != actor.profile().actor_id && !actor.school_grant("ACCESS_CONTROL_READ") {
        return Err(Error::Forbidden);
    }
    repo.delete_responsibility(id)
}

pub fn members(repo: &impl StaffReads, actor: &Actor) -> Result<Vec<StaffMember>> {
    actor.require_staff(&actor.profile().school_id)?;
    if !actor.school_grant("STAFF_READ") {
        return Ok(vec![shell::member(repo, actor, &actor.profile().actor_id)?]);
    }
    let mut rows = repo.members()?;
    rows.retain(|r| r.school_id == actor.profile().school_id);
    Ok(rows)
}
pub fn assignments(repo: &impl StaffReads, actor: &Actor) -> Result<Vec<Assignment>> {
    actor.require_staff(&actor.profile().school_id)?;
    let own = (!actor.school_grant("ACCESS_CONTROL_READ")).then_some(&actor.profile().actor_id);
    let mut rows = repo.responsibilities(own, None)?;
    rows.retain(|row| {
        row.staff_id == actor.profile().actor_id
            || actor.school_for_year("ACCESS_CONTROL_READ", &row.academic_year_id)
    });
    Ok(rows)
}
pub struct Page {
    pub total: usize,
    pub staff: Vec<StaffMember>,
    pub class_groups: Vec<Class>,
    pub assignments: Vec<Assignment>,
    pub owner_subject_id: Option<SubjectId>,
    pub program: Program,
}
pub fn profile(
    repo: &impl StaffReads,
    session: &Session,
    school: &SchoolId,
    id: &ActorId,
) -> Result<Page> {
    session.actor.require_staff(school)?;
    project(repo, session, Query::default(), Some(id))
}
pub fn project(
    repo: &impl StaffReads,
    session: &Session,
    q: Query,
    profile: Option<&ActorId>,
) -> Result<Page> {
    let actor = &session.actor;
    let mut staff = members(repo, actor)?;
    if q.q.encode_utf16().count() > 240 || q.limit.is_some_and(|v| !(1..=100).contains(&v)) {
        return Err(Error::Invalid("Invalid staff directory query"));
    }
    let needle = q.q.trim().to_lowercase();
    let name = |m: &StaffMember| format!("{} {}", m.first_name, m.last_name).to_lowercase();
    staff.retain(|m| {
        m.account_kind == "human"
            && profile.is_none_or(|id| m.id == *id)
            && (needle.is_empty()
                || format!(
                    "{} {}",
                    name(m),
                    m.email.as_deref().unwrap_or("").to_lowercase()
                )
                .contains(&needle))
    });
    let school = repo.school_info()?;
    let mut assignments = assignments(repo, actor)?;
    let mut groups = shell::classes(repo, actor)?;
    if (profile.is_some() && !staff.is_empty() || matches!(q.sort, Sort::Classes))
        && !actor
            .profile()
            .grants
            .iter()
            .any(|g| g.permission == "CLASS_READ")
    {
        return Err(Error::Forbidden);
    }
    if profile.is_none() {
        groups.retain(|c| Some(&c.academic_year_id) == actor.year());
    }
    let role = |m: &StaffMember| {
        if m.owner(&school) {
            "owner".into()
        } else {
            m.profile_role.as_deref().unwrap_or("staff").to_lowercase()
        }
    };
    let class_name = |m: &StaffMember| {
        assignments
            .iter()
            .filter(|a| a.staff_id == m.id)
            .find_map(|a| {
                groups
                    .iter()
                    .find(|g| Some(&g.id) == a.class_group_id.as_ref())
            })
            .or_else(|| {
                groups
                    .iter()
                    .filter(|g| g.homeroom_staff_id.as_ref() == Some(&m.id))
                    .min_by_key(|c| c.id.as_str())
            })
            .map_or_else(String::new, |c| c.name.to_lowercase())
    };
    staff.sort_by(|a, b| {
        let key = match q.sort {
            Sort::Roster => {
                return (&a.last_name, &a.first_name, a.id.as_str()).cmp(&(
                    &b.last_name,
                    &b.first_name,
                    b.id.as_str(),
                ));
            }
            Sort::Name => name(a).cmp(&name(b)),
            Sort::Role => role(a).cmp(&role(b)),
            Sort::Classes => class_name(a).cmp(&class_name(b)),
        };
        let key = if q.sort_dir == directory::Direction::Desc {
            key.reverse()
        } else {
            key
        };
        key.then_with(|| name(a).cmp(&name(b)))
            .then_with(|| a.id.as_str().cmp(b.id.as_str()))
    });
    let total = staff.len();
    let staff: Vec<_> = staff
        .into_iter()
        .skip(q.offset.unwrap_or(0) as usize)
        .take(q.limit.unwrap_or(50) as usize)
        .collect();
    let visible = |id: &ActorId| staff.iter().any(|s| s.id == *id);
    assignments.retain(|a| visible(&a.staff_id));
    groups.retain(|c| {
        c.homeroom_staff_id.as_ref().is_some_and(visible)
            || profile.is_some()
                && assignments
                    .iter()
                    .any(|a| a.class_group_id.as_ref() == Some(&c.id))
    });
    let mut program = Program::default();
    if assignments.iter().any(|a| a.class_subject_id.is_some()) {
        program = match teaching::program(repo, session) {
            Ok(p) => p,
            Err(Error::Forbidden) => Program::default(),
            Err(e) => return Err(e),
        };
        program.offerings.retain(|o| {
            assignments
                .iter()
                .any(|a| a.class_subject_id.as_ref() == Some(&o.id))
        });
        program
            .subjects
            .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    }
    Ok(Page {
        total,
        staff,
        class_groups: groups,
        assignments,
        owner_subject_id: school.owner_subject_id,
        program,
    })
}
