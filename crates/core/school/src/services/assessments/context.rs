use super::*;

pub(super) const WRITE: &str = "ASSESSMENT_MANAGE";
pub(super) const EDIT: &str = "GRADE_MANAGE";
pub(super) const READ: &str = "GRADE_READ";
pub(super) const VALIDATE: &str = "GRADE_VALIDATE";
pub(super) const VISIBLE: &[&str] = &[
    "ASSESSMENT_READ",
    READ,
    "CLASS_LOGBOOK_READ",
    EDIT,
    "TIMETABLE_READ",
    "ATTENDANCE_RECORD",
];

pub(super) struct Context {
    pub(super) class: Class,
    pub(super) offer: ClassSubject,
    pub(super) subject_name: Option<String>,
    pub(super) policy: Option<GradingPolicy>,
}
impl Context {
    pub(super) fn load(
        repo: &impl Assessments,
        actor: &Actor,
        id: &OfferingId,
        period: &str,
    ) -> Result<Self> {
        let program = repo.program(actor.year())?;
        let offer = program
            .offerings
            .into_iter()
            .find(|s| s.id == *id)
            .ok_or(Error::Forbidden)?;
        let class = repo.class(&offer.class_group_id)?;
        if class.school_id != actor.profile().school_id
            || actor.year().is_some_and(|y| *y != class.academic_year_id)
            || !repo.periods()?.iter().any(|p| {
                p.id == period
                    && p.school_id == class.school_id
                    && p.academic_year_id == class.academic_year_id
            })
        {
            return Err(Error::Forbidden);
        }
        let subject_name = program
            .subjects
            .into_iter()
            .find(|s| s.id == offer.subject_id && s.academic_year_id == class.academic_year_id)
            .map(|s| s.name);
        let policy = repo
            .grades()?
            .into_iter()
            .find(|g| g.id == class.grade_level_id && g.school_id == class.school_id)
            .and_then(|g| g.policy(&class.academic_year_id).cloned());
        Ok(Self {
            class,
            offer,
            subject_name,
            policy,
        })
    }
    pub(super) fn permits(&self, actor: &Actor, row: &Sheet, permission: &str) -> bool {
        actor.assessment_access(permission, &self.class, &self.offer, Some(row))
    }
    pub(super) fn authorize(
        repo: &impl Assessments,
        actor: &Actor,
        row: &Sheet,
        permissions: &[&str],
    ) -> Result<Self> {
        let context = Self::load(repo, actor, &row.class_subject_id, &row.period_id)?;
        if context.class.id != row.class_group_id
            || !permissions
                .iter()
                .any(|key| context.permits(actor, row, key))
        {
            return Err(Error::Forbidden);
        }
        Ok(context)
    }
}
pub(super) fn load(
    repo: &impl Assessments,
    actor: &Actor,
    id: &str,
    permissions: &[&str],
) -> Result<(Sheet, Context)> {
    let row = repo.assessment(id.trim())?.ok_or(Error::Forbidden)?;
    let context = Context::authorize(repo, actor, &row, permissions)?;
    Ok((row, context))
}
pub(super) fn date(repo: &impl Assessments, row: &Sheet) -> Result<Instant> {
    let lesson = if let Some(id) = &row.lesson_session_id {
        let l = repo.lesson(id)?;
        if l.class_group_id != row.class_group_id || l.class_subject_id != row.class_subject_id {
            return Err(Error::Forbidden);
        }
        Some(l.starts_at)
    } else {
        None
    };
    row.due_at.or(row.starts_at).or(lesson).ok_or_else(|| {
        conflict(
            "ASSESSMENT_DATE_REQUIRED",
            "An evaluation date is required to resolve its roster",
        )
    })
}
pub(super) fn roster(repo: &impl Assessments, sheet: &Sheet) -> Result<Vec<StudentId>> {
    if sheet.marks_status == Stage::Submitted {
        return Ok(sheet.marks_review.roster_student_ids.clone());
    }
    repo.participants(
        &sheet.class_group_id,
        date(repo, sheet)?,
        Some(&sheet.class_subject_id),
    )
}
pub(super) fn save(repo: &impl Assessments, row: &Sheet, context: &Context) -> Result<()> {
    repo.store_assessment(row)?;
    let ids = if row.marks_status == Stage::Submitted {
        row.marks_review.roster_student_ids.clone()
    } else {
        repo.participants(&row.class_group_id, date(repo, row)?, None)?
    };
    repo.project_grading(row, &context.class.academic_year_id, &ids)?;
    crate::services::reporting::invalidation::sheet_changed(repo, row)
}
pub(super) fn unlocked(repo: &impl Assessments, sheet: &Sheet, student: &StudentId) -> Result<()> {
    if repo.grade_published(&sheet.period_id, &sheet.id, student)? {
        return Err(conflict(
            "PUBLISHED_REPORT_CARD_IMMUTABLE",
            "A published report card is immutable",
        ));
    }
    Ok(())
}
pub(super) fn roster_with_marks(
    repo: &impl Assessments,
    sheet: &Sheet,
    results: &[Mark],
) -> Result<Vec<StudentId>> {
    let mut ids = roster(repo, sheet)?;
    for m in results {
        if !ids.contains(&m.student_id) {
            ids.push(m.student_id.clone())
        }
    }
    Ok(ids)
}
pub(crate) fn accessible(
    repo: &impl Assessments,
    actor: &Actor,
    keys: &[&str],
) -> Result<Vec<Sheet>> {
    if !matches!(actor.profile().kind, Kind::Teacher | Kind::Staff) {
        return Err(Error::Forbidden);
    }
    let classes = repo
        .classes()?
        .into_iter()
        .filter(|c| {
            c.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == c.academic_year_id)
        })
        .collect::<Vec<_>>();
    let ids = classes.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    let program = repo.program(actor.year())?;
    let rows = repo.evaluations(&ids)?;
    if !keys
        .iter()
        .any(|key| actor.profile().grants.iter().any(|g| &g.permission == key))
    {
        return Err(Error::Forbidden);
    }
    Ok(rows
        .into_iter()
        .filter(|row| {
            let Some(class) = classes.iter().find(|c| c.id == row.class_group_id) else {
                return false;
            };
            let Some(offer) = program
                .offerings
                .iter()
                .find(|s| s.id == row.class_subject_id)
            else {
                return false;
            };
            keys.iter()
                .any(|key| actor.assessment_access(key, class, offer, Some(row)))
        })
        .collect())
}
/// A lesson supplies the date for evaluations that have no explicit time.
/// A changed date must not strand a recorded mark outside the participant roster.
pub(crate) fn moved(
    repo: &impl Assessments,
    class: &Class,
    lesson: &calendar::LessonSession,
) -> Result<()> {
    for mut row in repo
        .evaluations(std::slice::from_ref(&class.id))?
        .into_iter()
        .filter(|s| {
            s.lesson_session_id.as_ref() == Some(&lesson.id)
                && s.due_at.is_none()
                && s.starts_at.is_none()
        })
    {
        let eligible =
            repo.participants(&class.id, lesson.starts_at, Some(&row.class_subject_id))?;
        if repo
            .assessment_results(std::slice::from_ref(&row.id))?
            .iter()
            .any(|m| !eligible.contains(&m.student_id))
        {
            return Err(conflict(
                "SUBJECT_ENROLLMENT_HISTORY_CONFLICT",
                "The new occurrence date or subject would contradict saved marks or attendance",
            ));
        }
        row.advance(1)?;
        repo.store_assessment(&row)?;
        let ids = if row.marks_status == Stage::Submitted {
            row.marks_review.roster_student_ids.clone()
        } else {
            repo.participants(&class.id, lesson.starts_at, None)?
        };
        repo.project_grading(&row, &class.academic_year_id, &ids)?;
        crate::services::reporting::invalidation::sheet_changed(repo, &row)?
    }
    Ok(())
}
