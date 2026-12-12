use crate::family::Catalog;
use edaya_authorization::Actor;
use edaya_domain::{catalog::*, *};
use std::collections::BTreeMap;

pub trait StaffCatalog: Catalog {
    fn staff(&self, id: &ActorId) -> Result<Option<StaffMember>>;
    fn periods(&self) -> Result<Vec<Period>>;
    fn definitions(&self) -> Result<Vec<PeriodDefinition>>;
    fn grades(&self) -> Result<Vec<Grade>>;
    fn classes(&self) -> Result<Vec<Class>>;
    fn totals(&self) -> Result<Population>;
    fn active_counts(&self, ids: &[ClassId]) -> Result<BTreeMap<String, u64>>;
}
#[derive(Default)]
pub struct Population {
    pub students: u64,
    pub guardians: u64,
    pub staff: u64,
    pub teachers: u64,
}
pub struct Counts {
    pub school_id: SchoolId,
    pub active: BTreeMap<String, u64>,
    pub population: Population,
}
pub struct Supplement {
    pub grades: Vec<Grade>,
    pub classes: Vec<Class>,
    pub definitions: Vec<PeriodDefinition>,
    pub counts: Counts,
}
pub fn member(repo: &impl StaffCatalog, actor: &Actor, id: &ActorId) -> Result<StaffMember> {
    actor.require_staff(&actor.profile().school_id)?;
    let own = actor.profile().actor_id == *id;
    if !own && !actor.school_grant("STAFF_READ") {
        return Err(Error::Forbidden);
    }
    let row = repo.staff(id)?.ok_or(Error::Missing)?;
    if row.school_id != actor.profile().school_id
        || (own && row.subject_id.as_ref() != Some(&actor.profile().subject_id))
    {
        return Err(Error::Forbidden);
    }
    Ok(row)
}
pub fn onboarding(repo: &impl StaffCatalog, actor: &Actor) -> Result<Onboarding> {
    let staff = member(repo, actor, &actor.profile().actor_id)?;
    let school = repo.school_info()?;
    if school.id != staff.school_id || staff.account_kind != "human" {
        return Err(Error::Forbidden);
    }
    Ok(staff.onboarding(
        &school,
        !repo.school_years()?.is_empty(),
        !repo.grades()?.is_empty(),
    ))
}
pub fn periods(repo: &impl StaffCatalog, actor: &Actor) -> Result<Vec<Period>> {
    actor.catalog(true)?;
    let periods = repo.periods()?;
    if periods
        .iter()
        .any(|p| p.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(periods)
}
pub fn definitions(repo: &impl StaffCatalog, actor: &Actor) -> Result<Vec<PeriodDefinition>> {
    actor.catalog(false)?;
    let definitions = repo.definitions()?;
    if definitions
        .iter()
        .any(|p| p.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(definitions)
}
pub fn classes(repo: &impl StaffCatalog, actor: &Actor) -> Result<Vec<Class>> {
    Ok(repo
        .classes()?
        .into_iter()
        .filter(|c| actor.class_visible(c))
        .collect())
}
fn visible_grades(
    repo: &impl StaffCatalog,
    actor: &Actor,
    classes: &[Class],
) -> Result<Vec<Grade>> {
    let school_wide = matches!(actor.profile().kind, Kind::Staff | Kind::Teacher)
        && [
            "CLASS_READ",
            "ACADEMIC_PROGRAM_READ",
            "ACADEMIC_PROGRAM_MANAGE",
        ]
        .iter()
        .any(|p| actor.school_grant(p));
    Ok(repo
        .grades()?
        .into_iter()
        .filter(|g| {
            g.school_id == actor.profile().school_id
                && (school_wide || classes.iter().any(|c| c.grade_level_id == g.id))
        })
        .collect())
}
pub fn grades(repo: &impl StaffCatalog, actor: &Actor) -> Result<Vec<Grade>> {
    visible_grades(repo, actor, &classes(repo, actor)?)
}
pub fn counts(
    repo: &impl StaffCatalog,
    actor: &Actor,
    school: &SchoolId,
    ids: &[ClassId],
) -> Result<Counts> {
    actor.require_staff(school)?;
    actor.catalog(false)?;
    let classes = repo.classes()?;
    let requested = ids
        .iter()
        .map(|id| classes.iter().find(|c| c.id == *id).ok_or(Error::Forbidden));
    count_classes(repo, actor, school, requested)
}

fn count_classes<'a>(
    repo: &impl StaffCatalog,
    actor: &Actor,
    school: &SchoolId,
    classes: impl Iterator<Item = Result<&'a Class>>,
) -> Result<Counts> {
    let mut visible = vec![];
    let mut active = BTreeMap::new();
    for class in classes {
        let c = class?;
        let id = &c.id;
        if !actor.class_access("CLASS_READ", c) {
            return Err(Error::Forbidden);
        }
        active.insert(id.to_string(), 0);
        if actor.class_access("ENROLLMENT_READ", c) {
            visible.push(id.clone());
        }
    }
    if !visible.is_empty() {
        active.extend(repo.active_counts(&visible)?);
    }
    let mut population = repo.totals()?;
    if !actor.school_grant("STUDENT_READ") {
        population.students = 0
    }
    if !actor.school_grant("PARENT_READ") {
        population.guardians = 0
    }
    if !actor.school_grant("STAFF_READ") {
        population.staff = 0;
        population.teachers = 0
    }
    Ok(Counts {
        school_id: school.clone(),
        active,
        population,
    })
}
pub fn supplement(
    repo: &impl StaffCatalog,
    actor: &Actor,
    school: &SchoolId,
) -> Result<Supplement> {
    actor.require_staff(school)?;
    actor.catalog(false)?;
    let classes = classes(repo, actor)?;
    Ok(Supplement {
        grades: visible_grades(repo, actor, &classes)?,
        definitions: definitions(repo, actor)?,
        counts: count_classes(repo, actor, school, classes.iter().map(Ok))?,
        classes,
    })
}
pub struct AcademicContext {
    pub school: School,
    pub years: Vec<AcademicYear>,
    pub periods: Vec<Period>,
}
pub fn academic(
    repo: &impl StaffCatalog,
    actor: &Actor,
    school: &SchoolId,
) -> Result<AcademicContext> {
    actor.require_staff(school)?;
    Ok(AcademicContext {
        school: crate::family::school(repo, actor)?,
        years: crate::family::years(repo, actor)?,
        periods: periods(repo, actor)?,
    })
}
