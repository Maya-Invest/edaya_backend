use super::*;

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
