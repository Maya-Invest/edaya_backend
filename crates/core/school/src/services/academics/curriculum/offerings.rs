use super::*;
use crate::domain::{
    enrollment::participation::day_start, school_life::logbook::ChapterLink,
    timetable::calendar::Status,
};
use crate::services::enrollment::participation::{invalidate, withdraw};

pub(super) fn mirror(
    repo: &impl Curriculum,
    a: &Actor,
    c: &Class,
    s: &Subject,
    provided: Option<&String>,
    at: Instant,
) -> Result<()> {
    allow(
        s.school_id == c.school_id
            && s.grade_level_id == c.grade_level_id
            && s.academic_year_id == c.academic_year_id,
    )?;
    let current = repo
        .subject_offerings(&s.id)?
        .into_iter()
        .find(|v| v.class_group_id == c.id);
    let row = if let Some(row) = current {
        if provided.is_some_and(|id| id != row.id.as_str()) {
            return Err(denied(
                "IMPORT_TARGET_CHANGED",
                "The reviewed offering identity is no longer available",
            ));
        }
        row
    } else {
        let id = provided.cloned().unwrap_or_else(|| repo.generate_id());
        let row = s.mirrored(c, OfferingId::new(&id)?, at);
        allow(a.offering_access(MANAGE, c, &row, None) || a.class_access("SCHOOL_CONFIGURE", c))?;
        if repo.offering_row(&row.id)?.is_some() {
            return Err(denied("DUPLICATE_ID", "Class subject ID is already in use"));
        }
        repo.insert_offering(&row)?;
        if row.is_offered {
            required(repo, c, &row, at)?
        }
        row
    };
    let links = repo.chapter_links(from_ref(&row.id))?;
    for ch in repo.matters(from_ref(&s.id))? {
        if !links.iter().any(|l| l.subject_matter_id == ch.id) {
            let link = ChapterLink::mirror(&row.id, &ch.id, at);
            if repo.chapter_link(&link.id)?.is_some() {
                return Err(denied("DUPLICATE_ID", "Chapter link already exists"));
            }
            repo.store_linked_chapter(&link)?
        }
    }
    Ok(())
}
pub(super) fn required(
    repo: &impl Curriculum,
    c: &Class,
    row: &ClassSubject,
    at: Instant,
) -> Result<()> {
    let school = repo.school_info()?;
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.id == c.academic_year_id && y.school_id == school.id)
        .ok_or(Error::Forbidden)?;
    let bounds = (
        day_start(year.start_date, &school.time_zone, false)?,
        day_start(year.end_date, &school.time_zone, true)?,
    );
    let current = repo
        .offering_selections(from_ref(&row.id))?
        .into_iter()
        .filter(|(_, r)| r.deleted_at.is_none())
        .map(|(e, r)| (e.id, r))
        .collect::<HashMap<_, _>>();
    for placement in repo.class_placements(&c.id)? {
        let old = current.get(&placement.id);
        if let Some(next) =
            row.compulsory(&placement, old, bounds, at, || repo.next_selection_id())?
        {
            repo.save_selection(&next)?;
            invalidate(repo, c, &row.id, old, Some(&next), at)?
        }
    }
    Ok(())
}
fn disable(
    repo: &impl Curriculum,
    a: &Actor,
    c: &Class,
    row: &ClassSubject,
    at: Instant,
) -> Result<()> {
    if repo.future_assessments(&row.id, at)? {
        return Err(denied(
            "SUBJECT_OFFERING_FUTURE_ASSESSMENTS",
            "Resolve future assessments before disabling this subject",
        ));
    }
    let scope = crate::ports::timetable::LessonScope {
        classes: vec![],
        subjects: vec![row.id.clone()],
        lessons: vec![],
    };
    let lessons = repo
        .sessions(&scope, None)?
        .into_iter()
        .filter(|l| l.ends_at > at && l.status != Status::Cancelled)
        .collect::<Vec<_>>();
    for l in &lessons {
        if l.school_id != c.school_id
            || l.class_group_id != c.id
            || l.starts_at < at
            || !l.timetable_generated
            || l.status != Status::Pending
            || l.is_exception
            || l.session_note.as_ref().is_some_and(|n| !n.is_empty())
            || repo.protected_lesson(&l.id)?
        {
            return Err(denied(
                "SUBJECT_OFFERING_PROTECTED_LESSONS",
                "Resolve protected or ongoing lessons before disabling this subject",
            ));
        }
    }
    for (p, v) in repo.offering_selections(from_ref(&row.id))? {
        if v.deleted_at.is_none() {
            withdraw(repo, &v, &p.student_id, &a.profile().actor_id, at)?;
            invalidate(repo, c, &row.id, Some(&v), None, at)?
        }
    }
    for mut l in lessons {
        l.status = Status::Cancelled;
        repo.save_session(&l, None)?
    }
    Ok(())
}
fn lookup(repo: &impl Curriculum, a: &Actor, id: &OfferingId) -> Result<(Class, ClassSubject)> {
    let row = repo.offering_row(id)?.ok_or(Error::Forbidden)?;
    let c = repo.class(&row.class_group_id)?;
    a.require_staff(&c.school_id)?;
    allow(a.offering_access(MANAGE, &c, &row, None))?;
    Ok((c, row))
}
pub fn offer(repo: &impl Curriculum, a: &Actor, q: Offer, at: Instant) -> Result<ClassSubject> {
    let (c, mut row) = lookup(repo, a, &q.class_subject_id)?;
    row.check_roster(Some(q.expected_participation_revision))?;
    if row.is_offered == q.is_offered {
        return Ok(row);
    }
    row.is_offered = q.is_offered;
    row.advance_roster()?;
    repo.store_offering(&row)?;
    if !row.is_offered {
        disable(repo, a, &c, &row, at)?
    } else if !repo
        .subject_row(&row.subject_id)?
        .ok_or(Error::Storage)?
        .is_optional
    {
        required(repo, &c, &row, at)?
    }
    repo.offering_row(&row.id)?.ok_or(Error::Storage)
}
pub fn timetable(repo: &impl Curriculum, a: &Actor, q: SubjectHours) -> Result<ClassSubject> {
    let (_, mut row) = lookup(repo, a, &q.class_subject_id)?;
    q.update(&mut row.workload)?;
    repo.store_offering(&row)?;
    Ok(row)
}
pub fn reject_delete(repo: &impl Curriculum, a: &Actor, id: &str) -> Result<()> {
    lookup(repo, a, &OfferingId::new(id)?)?;
    Err(denied(
        "CLASS_SUBJECT_MANAGED_BY_SUBJECT",
        "Remove subjects through curriculum management; disable individual class offerings instead",
    ))
}
