use crate::Profiles;
use edaya_authorization::Actor;
use edaya_domain::{
    attendance::{Record, Sheet},
    family::*,
    *,
};

pub struct Choices {
    pub school: School,
    pub children: Vec<Student>,
    pub years: Vec<AcademicYear>,
    pub enrollments: Vec<(Enrollment, String)>,
}

pub struct Page {
    pub limit: u32,
    pub offset: u32,
}

pub trait Catalog {
    fn school_info(&self) -> Result<School>;
    fn school_years(&self) -> Result<Vec<AcademicYear>>;
}
pub trait Families: Profiles + Catalog {
    fn relationship(&self, guardian: &ActorId, student: &StudentId)
    -> Result<Option<GuardianLink>>;
    fn priority_taken(&self, row: &GuardianLink) -> Result<bool>;
    fn store_link(&self, row: &GuardianLink) -> Result<()>;
    fn children(&self, guardian: &ActorId) -> Result<Vec<Student>>;
    fn placements(&self, guardian: &ActorId) -> Result<Vec<(Enrollment, String)>>;
    fn marks(
        &self,
        guardian: &ActorId,
        year: &YearId,
        student: &StudentId,
        page: Page,
    ) -> Result<Vec<Record>>;
    fn sheets(
        &self,
        guardian: &ActorId,
        year: &YearId,
        ids: &[SheetId],
        page: Page,
    ) -> Result<Vec<Sheet>>;
    fn save_guardian(&self, guardian: &Guardian) -> Result<()>;
}

fn selected_year<'a>(actor: &'a Actor, years: &'a [AcademicYear]) -> Option<&'a YearId> {
    actor.year().or_else(|| {
        years
            .iter()
            .find(|y| y.status == "published")
            .map(|y| &y.id)
    })
}

pub fn choices(repo: &impl Families, actor: &Actor) -> Result<Choices> {
    let guardian = actor.require_guardian()?;
    let school = repo.school_info()?;
    let years = repo.school_years()?;
    let children = repo.children(guardian)?;
    if school.id != actor.profile().school_id
        || years.iter().any(|y| y.school_id != school.id)
        || children.iter().any(|c| c.school_id != school.id)
    {
        return Err(Error::Forbidden);
    }
    // The initial child picker needs history so it can offer a year selection.
    let enrollments = repo.placements(guardian)?;
    for child in &children {
        actor.require_child(&child.id)?;
    }
    for (row, _) in &enrollments {
        actor.require_child(&row.student_id)?;
    }
    Ok(Choices {
        school,
        children,
        years,
        enrollments,
    })
}

/// The family client reads the class for a selected child's enrollment.
pub fn enrolled_classes(
    repo: &(impl Families + crate::shell::StaffCatalog),
    actor: &Actor,
) -> Result<Vec<Class>> {
    let guardian = actor.require_guardian()?;
    let placements = repo.placements(guardian)?;
    for (placement, _) in &placements {
        actor.require_child(&placement.student_id)?;
    }
    Ok(repo
        .classes()?
        .into_iter()
        .filter(|class| {
            class.school_id == actor.profile().school_id
                && actor
                    .year()
                    .is_none_or(|year| year == &class.academic_year_id)
                && placements.iter().any(|(placement, _)| {
                    placement.active()
                        && placement.class_group_id == class.id
                        && placement.academic_year_id == class.academic_year_id
                })
        })
        .collect())
}

pub fn attendance(
    repo: &impl Families,
    actor: &Actor,
    student: &StudentId,
    page: Page,
) -> Result<Vec<Record>> {
    actor.require_child(student)?;
    let years = repo.school_years()?;
    let Some(year) = selected_year(actor, &years) else {
        return Ok(vec![]);
    };
    let rows = repo.marks(actor.require_guardian()?, year, student, page)?;
    if rows
        .iter()
        .any(|r| r.school_id != actor.profile().school_id || &r.entry.student_id != student)
    {
        return Err(Error::Forbidden);
    }
    Ok(rows)
}

pub fn sheets(
    repo: &impl Families,
    actor: &Actor,
    ids: &[SheetId],
    page: Page,
) -> Result<Vec<Sheet>> {
    let guardian = actor.require_guardian()?;
    let years = repo.school_years()?;
    let Some(year) = selected_year(actor, &years) else {
        return Ok(vec![]);
    };
    let mut rows = repo.sheets(guardian, year, ids, page)?;
    for sheet in &mut rows {
        if !sheet.submitted() || sheet.school_id != actor.profile().school_id {
            return Err(Error::Forbidden);
        }
        // Families use a sheet as the dated anchor of a mark. The class roster,
        // teacher's draft and change history belong to the classroom.
        sheet.draft_entries.clear();
        sheet.roster_student_ids.clear();
        sheet.history.clear();
    }
    Ok(rows)
}

// The pinned guardian-link save gate accepts closed placements as well.
fn enrolled_here(
    repo: &impl crate::placement::Placements,
    school: &SchoolId,
    student: &StudentId,
) -> Result<()> {
    for enrollment in repo.history(student)? {
        if enrollment.student_id == *student
            && repo.class(&enrollment.class_group_id)?.school_id == *school
        {
            return Ok(());
        }
    }
    Err(Error::Forbidden)
}

pub fn link(
    repo: &(impl Families + crate::placement::Placements),
    actor: &Actor,
    cmd: LinkCommand,
    create: bool,
    now: Instant,
) -> Result<GuardianLink> {
    actor.manage_guardian()?;
    let school = &actor.profile().school_id;
    if repo.student(&cmd.student_id)?.school_id != *school
        || repo.guardian(&cmd.guardian_id)?.school_id != *school
    {
        return Err(Error::Forbidden);
    }
    let previous = repo.relationship(&cmd.guardian_id, &cmd.student_id)?;
    let row = cmd.resolve(school, previous, create, now)?;
    if row.emergency_contact_priority.is_some() && repo.priority_taken(&row)? {
        return Err(Error::Conflict(
            "DUPLICATE_EMERGENCY_PRIORITY",
            "Another guardian already has this emergency contact priority for this student".into(),
        ));
    }
    enrolled_here(repo, school, &row.student_id)?;
    repo.store_link(&row)?;
    Ok(row)
}
pub fn update(
    repo: &impl crate::files::Files,
    actor: &Actor,
    mut patch: UpdateGuardian,
) -> Result<Guardian> {
    if actor.profile().kind == Kind::Guardian {
        if actor.profile().actor_id != patch.guardian_id
            || !matches!(patch.has_access, Change::Keep)
        {
            return Err(Error::Forbidden);
        }
    } else {
        actor.manage_guardian()?
    }
    let current = repo.guardian(&patch.guardian_id)?;
    if current.school_id != actor.profile().school_id {
        return Err(Error::Forbidden);
    }
    let preferences = std::mem::take(&mut patch.student_notification_preferences);
    let before = current.photo_url.clone();
    let next = current.update(patch)?;
    crate::files::validate_photo(repo, "guardian", &next.id, before, &next.photo_url)?;
    let mut seen = std::collections::HashSet::new();
    for preference in preferences {
        if !seen.insert(preference.student_id.clone()) {
            return Err(Error::Conflict(
                "DUPLICATE_GUARDIAN_STUDENT_PREFERENCE",
                "Each student must appear once".into(),
            ));
        }
        let mut row = repo
            .relationship(&next.id, &preference.student_id)?
            .ok_or(Error::Missing)?;
        if row.school_id != next.school_id {
            return Err(Error::Forbidden);
        }
        enrolled_here(repo, &next.school_id, &row.student_id)?;
        row.preferences(preference);
        repo.store_link(&row)?;
    }
    repo.save_guardian(&next)?;
    Ok(next)
}
pub fn school(repo: &impl Catalog, actor: &Actor) -> Result<School> {
    actor.catalog(false)?;
    let school = repo.school_info()?;
    if school.id != actor.profile().school_id {
        return Err(Error::Forbidden);
    }
    Ok(school)
}
pub fn years(repo: &impl Catalog, actor: &Actor) -> Result<Vec<AcademicYear>> {
    actor.catalog(true)?;
    let rows = repo.school_years()?;
    if rows
        .iter()
        .any(|y| y.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(rows)
}
