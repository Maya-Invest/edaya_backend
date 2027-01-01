use super::*;

pub fn scales(repo: &impl Grading, actor: &Actor) -> Result<Vec<GradeScale>> {
    if ![SCALE, CONFIG, "GRADE_READ"]
        .iter()
        .any(|a| actor.school_grant(a))
    {
        return Err(Error::Forbidden);
    }
    Ok(repo
        .scales()?
        .into_iter()
        .filter(|s| s.school_id == actor.profile().school_id)
        .collect())
}
pub fn scale(repo: &impl Grading, actor: &Actor, c: ScaleEdit, now: Instant) -> Result<GradeScale> {
    let p = actor.profile();
    if p.kind != Kind::Staff || !actor.school_grant(SCALE) {
        return Err(Error::Forbidden);
    }
    required(&c.request_id)?;
    required(&c.id)?;
    let stored = repo.scales()?.into_iter().find(|s| s.id == c.id);
    if stored.as_ref().is_some_and(|s| s.school_id != p.school_id) {
        return Err(Error::Forbidden);
    }
    let edit = Edit::Scale(&c);
    if let Some(replay) = repo.previous_edit(p, edit)? {
        return replay.or(stored).ok_or(Error::Missing);
    }
    let used = repo
        .grades()?
        .iter()
        .any(|g| g.grading_policies.iter().any(|p| p.scale.id == c.id));
    let row = c.apply(&p.school_id, stored, used, now, || repo.generate_id())?;
    let delete = c.action == ScaleAction::Delete;
    repo.store_scale(&row, delete)?;
    repo.commit_edit(p, edit, delete.then_some(&row), now)?;
    Ok(row)
}
pub fn report_modules(repo: &impl Grading, actor: &Actor) -> Result<Vec<ReportModule>> {
    Ok(repo
        .report_modules()?
        .into_iter()
        .filter(|row| {
            row.school_id == actor.profile().school_id
                && actor
                    .year()
                    .is_none_or(|year| year == &row.academic_year_id)
                && VIEW.iter().any(|access| {
                    actor.grade_access(access, &row.grade_level_id, &row.academic_year_id)
                })
        })
        .collect())
}
pub(super) fn scope(
    repo: &impl Grading,
    actor: &Actor,
    grade: &GradeId,
    year: &YearId,
    write: bool,
) -> Result<(Grade, AcademicYear)> {
    if if write {
        actor.profile().kind != Kind::Staff || !actor.grade_access(CONFIG, grade, year)
    } else {
        !VIEW.iter().any(|a| actor.grade_access(a, grade, year))
    } {
        return Err(Error::Forbidden);
    }
    let school = &actor.profile().school_id;
    let level = repo
        .grades()?
        .into_iter()
        .find(|r| r.id == *grade && r.school_id == *school)
        .ok_or(Error::Forbidden)?;
    let year = repo
        .school_years()?
        .into_iter()
        .find(|r| r.id == *year && r.school_id == *school)
        .ok_or(Error::Forbidden)?;
    Ok((level, year))
}
pub fn policy(
    repo: &impl Grading,
    actor: &Actor,
    c: PolicyEdit,
    retry: bool,
    now: Instant,
) -> Result<Grade> {
    required(&c.request_id)?;
    if retry == c.scale_id.is_some() || retry == c.confirmed.is_some() {
        return Err(Error::Invalid("Invalid grading configuration"));
    }
    let (mut level, y) = scope(repo, actor, &c.grade_level_id, &c.academic_year_id, true)?;
    // A school chooses its scales while it prepares the year, before day one.
    if y.status != "published" || now > y.end_date {
        return Err(conflict(
            "GRADING_CURRENT_YEAR_REQUIRED",
            "Grading changes apply only to a published academic year that has not ended",
        ));
    }
    let edit = Edit::Policy(&c);
    if repo.previous_edit(actor.profile(), edit)?.is_some() {
        return Ok(level);
    }
    let scale = if let Some(id) = &c.scale_id {
        Some(
            repo.scales()?
                .into_iter()
                .find(|s| s.id == *id && s.school_id == level.school_id)
                .ok_or(Error::Forbidden)?,
        )
    } else {
        None
    };
    c.apply(&mut level, scale, repo.generate_id())?;
    repo.update_grade(&level)?;
    repo.commit_edit(actor.profile(), edit, None, now)?;
    Ok(level)
}
