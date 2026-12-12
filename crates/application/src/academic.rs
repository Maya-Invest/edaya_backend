use crate::{participation::Subjects, shell::StaffCatalog};
use edaya_authorization::Actor;
use edaya_domain::{
    academic::{Resource, Save},
    catalog::{Period, PeriodDefinition},
    participation::Participation,
    *,
};

pub trait CalendarWrites: StaffCatalog + Subjects {
    fn write_year(&self, year: &AcademicYear) -> Result<()>;
    fn write_period(&self, period: &Period) -> Result<()>;
    fn write_definition(&self, row: &PeriodDefinition) -> Result<()>;
    fn dependent(&self, resource: Resource, id: &str) -> Result<bool>;
    fn remove_entry(&self, resource: Resource, id: &str) -> Result<()>;
    fn enrollments_in(
        &self,
        year: &YearId,
        period: Option<&str>,
    ) -> Result<Vec<(Enrollment, Participation)>>;
}
fn require(actor: &Actor, school: &SchoolId, lifecycle: bool) -> Result<()> {
    actor.require_staff(school)?;
    if !actor.school_grant(if lifecycle {
        "SCHOOL_LIFECYCLE_MANAGE"
    } else {
        "SCHOOL_CONFIGURE"
    }) {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub fn save(repo: &impl CalendarWrites, actor: &Actor, row: &Save) -> Result<()> {
    match row {
        Save::Year(y) => {
            let years = repo.school_years()?;
            let previous = years.iter().find(|v| v.id == y.id);
            require(
                actor,
                &y.school_id,
                previous.is_some_and(|v| y.lifecycle_only(v)),
            )?;
            if previous.map_or("draft", |v| v.status.as_str()) != y.status {
                require(actor, &y.school_id, true)?
            }
            y.validate_edit(previous, &years, &repo.periods()?)?;
            repo.write_year(y)?;
            if previous.is_some_and(|p| p.start_date != y.start_date || p.end_date != y.end_date) {
                let zone = repo.school_info()?.time_zone;
                for (placement, mut selection) in repo.enrollments_in(&y.id, None)? {
                    y.bound_selection(&mut selection, &placement, &zone)?;
                    repo.save_selection(&selection)?;
                }
            }
        }
        Save::Period(p) => {
            let periods = repo.periods()?;
            let prev = periods.iter().find(|r| r.id == p.id);
            require(
                actor,
                &p.school_id,
                prev.is_some_and(|v| p.lifecycle_only(v)),
            )?;
            if p.is_published != prev.is_some_and(|v| v.is_published) {
                require(actor, &p.school_id, true)?
            }
            if prev.is_some_and(|v| v.academic_year_id != p.academic_year_id)
                && repo.dependent(Resource::Period, &p.id)?
            {
                return Err(Error::Conflict(
                    "ACADEMIC_PERIOD_HAS_DEPENDENCIES",
                    "An enrollment period cannot be moved to another school or academic year"
                        .into(),
                ));
            }
            let year = repo
                .school_years()?
                .into_iter()
                .find(|y| y.id == p.academic_year_id)
                .ok_or(Error::Forbidden)?;
            p.validate_edit(prev, &year, &periods)?;
            repo.write_period(p)?;
            if prev.is_some_and(|v| v.start_date != p.start_date || v.end_date != p.end_date) {
                let zone = repo.school_info()?.time_zone;
                for (_, mut selection) in repo.enrollments_in(&year.id, Some(&p.id))? {
                    p.reconcile(&mut selection, &zone)?;
                    repo.save_selection(&selection)?;
                }
            }
        }
        Save::Definition(d) => {
            require(actor, &d.school_id, false)?;
            d.validate_times()?;
            if !repo
                .school_years()?
                .iter()
                .any(|y| y.id == d.academic_year_id && y.school_id == d.school_id)
            {
                return Err(Error::Forbidden);
            }
            repo.write_definition(d)?;
        }
    }
    Ok(())
}
pub fn move_year(
    repo: &impl CalendarWrites,
    actor: &Actor,
    id: &YearId,
    publish: bool,
) -> Result<AcademicYear> {
    require(actor, &actor.profile().school_id, true)?;
    let years = repo.school_years()?;
    let mut year = years
        .iter()
        .find(|v| &v.id == id)
        .cloned()
        .ok_or(Error::Forbidden)?;
    if publish {
        if year.status != "draft" {
            return Err(Error::Conflict(
                "ACADEMIC_YEAR_NOT_DRAFT",
                format!("Academic year {id} must be draft to publish"),
            ));
        }
        if years.iter().any(|v| v.status == "published") {
            return Err(Error::Conflict("ACADEMIC_YEAR_ALREADY_PUBLISHED","Another academic year is already published. Archive it before publishing a new one.".into()));
        }
        year.status = "published".into();
    } else {
        if year.status != "published" {
            return Err(Error::Conflict(
                "ACADEMIC_YEAR_NOT_PUBLISHED",
                format!("Academic year {id} must be published to archive"),
            ));
        }
        year.status = "archived".into();
    }
    year.short_name = Some(academic::short_name(
        &year.name,
        year.short_name.as_deref(),
    )?);
    save(repo, actor, &Save::Year(year.clone()))?;
    Ok(year)
}
pub fn publish_period(repo: &impl CalendarWrites, actor: &Actor, id: &str) -> Result<Period> {
    require(actor, &actor.profile().school_id, true)?;
    let mut period = repo
        .periods()?
        .into_iter()
        .find(|v| v.id == id)
        .ok_or(Error::Forbidden)?;
    period.is_published = true;
    period.short_name = Some(academic::short_name(
        &period.name,
        period.short_name.as_deref(),
    )?);
    save(repo, actor, &Save::Period(period.clone()))?;
    Ok(period)
}
pub fn remove(repo: &impl CalendarWrites, actor: &Actor, kind: Resource, id: &str) -> Result<()> {
    require(actor, &actor.profile().school_id, false)?;
    match kind {
        Resource::Year => {
            let year = repo
                .school_years()?
                .into_iter()
                .find(|v| v.id.as_str() == id)
                .ok_or(Error::Forbidden)?;
            if year.status != "draft" {
                return Err(Error::Conflict(
                    "ACADEMIC_YEAR_NOT_DRAFT",
                    "Only draft academic years can be deleted".into(),
                ));
            }
            if repo.dependent(kind, id)? {
                return Err(Error::Conflict(
                    "ACADEMIC_YEAR_HAS_DEPENDENCIES",
                    "Cannot delete academic year: dependent records still exist".into(),
                ));
            }
        }
        Resource::Period => {
            let period = repo
                .periods()?
                .into_iter()
                .find(|v| v.id == id)
                .ok_or(Error::Forbidden)?;
            repo.school_years()?
                .into_iter()
                .find(|v| v.id == period.academic_year_id)
                .ok_or(Error::Forbidden)?
                .writable()?;
            if period.is_published {
                return Err(Error::Conflict(
                    "ACADEMIC_PERIOD_NOT_DRAFT",
                    "Only draft periods can be deleted".into(),
                ));
            }
            if repo.dependent(kind, id)? {
                return Err(Error::Conflict(
                    "ACADEMIC_PERIOD_HAS_DEPENDENCIES",
                    "Cannot delete academic period: dependent records still exist".into(),
                ));
            }
        }
        Resource::Definition => {
            if !repo.definitions()?.iter().any(|v| v.id == id) {
                return Err(Error::Forbidden);
            }
        }
    }
    repo.remove_entry(kind, id)
}
