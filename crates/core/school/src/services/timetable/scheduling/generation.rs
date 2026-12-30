use super::*;
use crate::ports::{
    people::IdGenerator,
    timetable::{GenerationInputs, LessonReplacement},
};
use std::collections::HashSet;

pub struct Workspace {
    pub base: curriculum::Workspace,
    pub events: Vec<home::Event>,
    pub lessons: Vec<LessonSession>,
    pub allocations: Vec<Allocation>,
    pub resources: Vec<Resource>,
    pub schedules: Vec<Schedule>,
    pub calendar: Vec<school_life::CalendarEntry>,
    pub homework: Vec<Sheet>,
}
fn optional<T: Default>(out: Result<T>) -> Result<T> {
    match out {
        Err(Error::Forbidden) => Ok(T::default()),
        other => other,
    }
}
pub fn workspace(repo: &impl Scheduling, s: &Session, q: Query, now: Instant) -> Result<Workspace> {
    let a = &s.actor;
    let id = &q.class_group_id;
    let c = repo.class(id)?;
    a.require_staff(&c.school_id)?;
    if a.year() != Some(&q.academic_year_id)
        || q.academic_year_id != c.academic_year_id
        || !a.class_visible(&c)
    {
        return Err(Error::Forbidden);
    }
    let dates = Dates {
        start_date: q.start_date,
        end_date: q.end_date,
    };
    let events = calendar::timetable(repo, s, For::Class(id), dates, now)?;
    let lesson_ids: Vec<_> = events
        .iter()
        .filter_map(|v| v.lesson_session_id.clone())
        .collect();
    let assessment_ids: Vec<_> = events
        .iter()
        .filter_map(|v| v.assessment_id.as_ref())
        .collect();
    let lessons = repo.sessions(
        &crate::ports::timetable::LessonScope {
            classes: vec![],
            subjects: vec![],
            lessons: lesson_ids.clone(),
        },
        None,
    )?;
    let mut base = curriculum::workspace(repo, s, id)?;
    let matches =
        |class: &Option<ClassId>, lesson: &Option<LessonId>, assessment: &Option<String>| {
            class.as_ref() == Some(id)
                || lesson.as_ref().is_some_and(|v| lesson_ids.contains(v))
                || assessment
                    .as_ref()
                    .is_some_and(|v| assessment_ids.contains(&v))
        };
    base.staff = crate::services::people::staff::assignments(repo, a)?
        .into_iter()
        .filter(|r| {
            matches(&r.class_group_id, &r.lesson_session_id, &r.assessment_id)
                || r.class_subject_id
                    .as_ref()
                    .is_some_and(|k| base.rows.iter().any(|v| v.id == *k))
        })
        .collect();
    base.members = crate::services::people::staff::members(repo, a)?
        .into_iter()
        .filter(|m| base.staff.iter().any(|v| v.staff_id == m.id))
        .collect();
    let allocations: Vec<_> = optional(allocations(repo, a))?
        .into_iter()
        .filter(|r| matches(&r.class_group_id, &r.lesson_session_id, &r.assessment_id))
        .collect();
    let resources = optional(resources(repo, a))?
        .into_iter()
        .filter(|r| allocations.iter().any(|v| v.resource_id == r.id))
        .collect();
    let schedules = optional(schedules(repo, a))?
        .into_iter()
        .filter(|v| v.class_group_id == *id)
        .collect();
    let calendar = optional(crate::services::school_life::calendar(repo, a))?
        .into_iter()
        .filter(|v| v.academic_year_id == q.academic_year_id)
        .collect();
    let homework = optional(crate::services::assessments::sheets(repo, a))?
        .into_iter()
        .filter(|v| {
            v.class_group_id == *id
                && v.kind == Category::Homework
                && q.period_id.as_ref().is_none_or(|p| *p == v.period_id)
        })
        .collect();
    Ok(Workspace {
        base,
        events,
        lessons,
        allocations,
        resources,
        schedules,
        calendar,
        homework,
    })
}
pub fn space(repo: &impl Scheduling, a: &Actor, q: Query) -> Result<Vec<planning::Cell>> {
    let c = repo.class(&q.class_group_id)?;
    if !a.class_access("TIMETABLE_READ", &c)
        || c.academic_year_id != q.academic_year_id
        || a.year().is_some_and(|v| *v != c.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.id == c.academic_year_id)
        .ok_or_else(planning::unknown)?;
    let range = Dates {
        start_date: q.start_date,
        end_date: q.end_date,
    };
    planning::validate(&year, range, &c)?;
    planning::Grid::build(
        repo.definitions()?,
        repo.calendar_events(Some(&year.id))?,
        &year,
        true,
    )
    .cells(Some(&c), range)
}

pub fn generate(
    repo: &(impl GenerationInputs + LessonReplacement + IdGenerator),
    a: &Actor,
    q: planning::Generate,
    at: Instant,
) -> Result<planning::Timetable> {
    let generation = prepare_generation(repo, a, q)?;
    let result = generation.input.plan(at, || repo.generate_id())?;
    generation.apply(
        repo,
        result.class_groups.iter().map(|g| g.sessions.as_slice()),
    )?;
    Ok(result)
}

/// The revision must cover the old rows too, including edits to lessons
/// that would still be eligible for replacement.
#[derive(serde::Serialize)]
pub struct Generation {
    pub input: planning::Input,
    replace: Vec<LessonSession>,
}

impl Generation {
    /// The caller verifies the revision and applies the replacement in one transaction.
    pub fn apply<'a>(
        &self,
        repo: &impl LessonReplacement,
        groups: impl IntoIterator<Item = &'a [LessonSession]>,
    ) -> Result<()> {
        let mut groups = groups.into_iter();
        let (start, end) = self.input.command.dates().utc()?;
        let mut rows = vec![];
        for class in &self.input.groups {
            let sessions = groups.next().ok_or(Error::Storage)?;
            for row in sessions {
                if row.school_id != class.school_id
                    || row.class_group_id != class.id
                    || !row.timetable_generated
                    || row.status != Status::Pending
                    || row.is_exception
                    || row.starts_at < start
                    || row.ends_at > end
                    || row.starts_at >= row.ends_at
                {
                    return Err(Error::Storage);
                }
                rows.push(row);
            }
        }
        if groups.next().is_some() {
            return Err(Error::Storage);
        }
        let ids: Vec<_> = self.replace.iter().map(|v| v.id.clone()).collect();
        repo.replace_generated(&ids, &rows)
    }
}

pub fn prepare_generation(
    repo: &impl GenerationInputs,
    a: &Actor,
    q: planning::Generate,
) -> Result<Generation> {
    let school = repo.school_info()?;
    a.require_staff(&school.id)?;
    let settings = q.settings(&school)?;
    let year = repo
        .school_years()?
        .into_iter()
        .find(|v| v.id == q.academic_year_id && v.school_id == school.id)
        .ok_or_else(|| {
            if q.class_group_id.is_some() {
                planning::unknown()
            } else {
                Error::Conflict(
                    "ACADEMIC_YEAR_NOT_FOUND",
                    "Academic year was not found".into(),
                )
            }
        })?;
    let mut groups = repo.planning_classes()?;
    if let Some(id) = &q.class_group_id {
        groups.retain(|c| c.id == *id);
        if groups.is_empty() {
            return Err(planning::unknown());
        }
    } else {
        groups.retain(|c| c.academic_year_id == year.id);
        if let Some(ids) = &q.class_group_ids {
            if ids.is_empty() || ids.iter().any(|id| !groups.iter().any(|c| c.id == *id)) {
                return Err(planning::unknown());
            }
            groups.retain(|c| ids.contains(&c.id))
        }
        groups.sort_by(|a, b| {
            (a.grade_order, &a.name, a.id.as_str()).cmp(&(b.grade_order, &b.name, b.id.as_str()))
        });
    }
    for c in &groups {
        planning::validate(&year, q.dates(), c)?;
        if !a.class_access("TIMETABLE_MANAGE", c)
            || a.year().is_some_and(|y| *y != c.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
    }
    let (periods, events) = repo.planning_calendar(&year.id)?;
    let grid = planning::Grid::build(periods, events, &year, settings.exclude_breaks);
    let (start, end) = q.dates().utc()?;
    let lessons = repo.lessons_between(start, end)?;
    let targets: HashSet<_> = groups.iter().map(|c| &c.id).collect();
    let candidates: Vec<_> = lessons
        .iter()
        .filter(|v| {
            v.school_id == school.id
                && targets.contains(&v.class_group_id)
                && v.timetable_generated
                && v.status == Status::Pending
                && !v.is_exception
                && v.session_note.as_deref().is_none_or(str::is_empty)
        })
        .map(|v| v.id.clone())
        .collect();
    let mut replaceable: HashSet<_> = HashSet::new();
    if !candidates.is_empty() {
        let protected: HashSet<_> = repo.protected_sessions(&candidates)?.into_iter().collect();
        replaceable.extend(candidates.into_iter().filter(|id| !protected.contains(id)));
    }
    let (replace, lessons) = lessons
        .into_iter()
        .partition(|v| replaceable.contains(&v.id));
    let resources = repo.teaching_resources(&year.id)?;
    let input = planning::Input {
        grid,
        settings,
        command: q,
        groups,
        program: resources.program,
        assignments: resources.assignments,
        active_teachers: resources
            .teachers
            .into_iter()
            .filter(|v| v.is_active && v.school_id == school.id)
            .map(|v| v.id)
            .collect(),
        absences: resources.absences,
        lessons,
        assessments: repo.assessments_between(start, end)?,
    };
    Ok(Generation { input, replace })
}
