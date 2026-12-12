use crate::{
    Session,
    attendance::Attendance,
    family::Families,
    home::{self, Home},
};
use edaya_authorization::Actor;
use edaya_domain::{calendar::*, home::Event, participation::day_start, teaching::Teaching, *};

pub struct LessonScope {
    pub classes: Vec<ClassId>,
    pub subjects: Vec<OfferingId>,
    pub lessons: Vec<LessonId>,
}
impl LessonScope {
    fn permits(&self, c: &ClassId, s: Option<&OfferingId>, l: Option<&LessonId>) -> bool {
        self.classes.contains(c)
            || s.is_some_and(|s| self.subjects.contains(s))
            || l.is_some_and(|l| self.lessons.contains(l))
    }
}
pub struct StudentMark {
    pub id: String,
    pub date: Instant,
    pub lesson: Option<LessonId>,
    pub summary: Summary,
}
pub trait Calendar: Families + Home + Attendance {
    fn sessions(
        &self,
        scope: &LessonScope,
        range: Option<(Instant, Instant)>,
    ) -> Result<Vec<LessonSession>>;
    fn family_lessons(&self, guardian: &ActorId, year: &YearId) -> Result<Vec<LessonSession>>;
    fn assessments_in(&self, scope: &LessonScope, range: (Instant, Instant)) -> Result<Vec<Event>>;
    fn lesson_states(&self, ids: &[LessonId]) -> Result<Vec<(LessonId, bool, bool)>>;
    fn student_marks(
        &self,
        student: &StudentId,
        year: &YearId,
        dates: Dates,
        lessons: &[LessonId],
    ) -> Result<Vec<StudentMark>>;
    fn conflict(&self, row: &LessonSession) -> Result<bool>;
    fn save_session(&self, row: &LessonSession, sheet: Option<&attendance::Sheet>) -> Result<()>;
}

fn scope(
    repo: &impl Calendar,
    session: &Session,
    only: Option<&ClassId>,
    schedule: bool,
) -> Result<LessonScope> {
    let actor = &session.actor;
    let mut allowed = LessonScope {
        classes: vec![],
        subjects: vec![],
        lessons: vec![],
    };
    if let Some(c) = &session.teaching {
        allowed.classes.clone_from(&c.homerooms);
        allowed.subjects.clone_from(&c.offerings);
        if let Some(id) = only {
            if !c.classes.contains(id) {
                return Err(Error::Forbidden);
            }
            allowed.classes.retain(|k| k == id);
            let subjects = repo.teacher_offerings(&allowed.subjects)?;
            allowed
                .subjects
                .retain(|o| subjects.iter().any(|s| s.offering == *o && s.class == *id));
        }
        return Ok(allowed);
    }
    actor.require_staff(&actor.profile().school_id)?;
    for c in repo.classes()? {
        if only.is_some_and(|id| *id != c.id)
            || actor.year().is_some_and(|y| *y != c.academic_year_id)
        {
            continue;
        }
        if actor.class_access("TIMETABLE_READ", &c)
            || (!schedule
                && [
                    "TIMETABLE_MANAGE",
                    "GRADE_MANAGE",
                    "ATTENDANCE_RECORD",
                    "CLASS_LOGBOOK_READ",
                    "CLASS_LOGBOOK_MANAGE",
                    "DISCIPLINE_CREATE",
                ]
                .iter()
                .any(|p| actor.class_access(p, &c)))
        {
            allowed.classes.push(c.id);
        }
    }
    if !schedule {
        for g in &actor.profile().grants {
            if !matches!(
                g.permission.as_str(),
                "ATTENDANCE_RECORD"
                    | "GRADE_MANAGE"
                    | "CLASS_LOGBOOK_READ"
                    | "CLASS_LOGBOOK_MANAGE"
                    | "DISCIPLINE_CREATE"
            ) {
                continue;
            }
            for s in &g.scopes {
                match s {
                    Scope::LessonSession {
                        lesson_session_id, ..
                    } => allowed.lessons.push(lesson_session_id.clone()),
                    Scope::Subject {
                        class_group_id: Some(c),
                        subject_id: Some(s),
                        ..
                    } => {
                        for o in repo.program(g.academic_year_id.as_ref())?.offerings {
                            if o.class_group_id == *c && o.subject_id.as_str() == s {
                                allowed.subjects.push(o.id)
                            }
                        }
                    }
                    _ => (),
                }
            }
        }
    }
    if only.is_some() && allowed.classes.is_empty() {
        return Err(Error::Forbidden);
    }
    Ok(allowed)
}

pub fn lessons(repo: &impl Calendar, session: &Session) -> Result<Vec<LessonSession>> {
    let actor = &session.actor;
    let rows = if actor.profile().kind == Kind::Guardian {
        let id = actor.require_guardian()?;
        let year = selected(repo, actor, actor.year())?;
        repo.family_lessons(id, &year.id)?
    } else {
        repo.sessions(&scope(repo, session, None, false)?, None)?
    };
    if rows
        .iter()
        .any(|s| s.school_id != actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(rows)
}

pub enum For<'a> {
    Class(&'a ClassId),
    Teacher(&'a ActorId),
}
pub fn timetable(
    repo: &impl Calendar,
    session: &Session,
    who: For<'_>,
    dates: Dates,
    now: Instant,
) -> Result<Vec<Event>> {
    build(repo, session, who, dates.utc()?, now)
}
fn build(
    repo: &impl Calendar,
    session: &Session,
    who: For<'_>,
    range: (Instant, Instant),
    now: Instant,
) -> Result<Vec<Event>> {
    let a = &session.actor;
    let classes = match who {
        For::Class(c) if a.profile().kind == Kind::Guardian => {
            if !crate::family::enrolled_classes(repo, a)?
                .iter()
                .any(|class| class.id == *c)
            {
                return Err(Error::Forbidden);
            }
            LessonScope {
                classes: vec![c.clone()],
                subjects: vec![],
                lessons: vec![],
            }
        }
        For::Class(c) => scope(repo, session, Some(c), true)?,
        For::Teacher(t) => {
            if !matches!(a.profile().kind, Kind::Staff | Kind::Teacher)
                || a.profile().kind == Kind::Teacher && *t != a.profile().actor_id
                || !repo
                    .teachers(Some(t))?
                    .iter()
                    .any(|row| row.id == *t && row.school_id == a.profile().school_id)
            {
                return Err(Error::Forbidden);
            }
            scope(repo, session, None, true)?
        }
    };
    let all = repo.sessions(&classes, Some(range))?;
    let mut events = Vec::new();
    for lesson in all {
        if lesson.school_id != a.profile().school_id
            || !classes.permits(
                &lesson.class_group_id,
                Some(&lesson.class_subject_id),
                Some(&lesson.id),
            )
        {
            return Err(Error::Forbidden);
        }
        if matches!(who, For::Teacher(id) if !lesson.timetable_teacher_ids.contains(id)) {
            continue;
        }
        events.push(lesson.event())
    }
    let assignments: Vec<_> = repo
        .assignments(None, a.year())?
        .into_iter()
        .filter(|row| row.effective(now))
        .collect();
    for mut event in repo.assessments_in(&classes, range)? {
        if !classes.permits(&event.class_group_id, event.class_subject_id.as_ref(), None) {
            return Err(Error::Forbidden);
        }
        if let For::Teacher(id)=who && !assignments.iter().any(|r|r.teacher_id==*id && matches!(&r.teaching,Teaching::Subject{class_subject_id} if Some(class_subject_id)==event.class_subject_id.as_ref())) {continue}
        event.subject_label = Some(event.title.clone());
        events.push(event);
    }
    events.sort_by_key(|e| e.starts_at);
    if !events.is_empty() {
        let teachers = repo.teachers(None)?;
        for event in &mut events {
            let name = |id: &ActorId, active: bool| {
                teachers
                    .iter()
                    .find(|t| {
                        t.school_id == a.profile().school_id
                            && t.id == *id
                            && (!active || t.is_active)
                    })
                    .map(|t| format!("{} {}", t.first_name, t.last_name))
            };
            let mut names: Vec<_> = event
                .timetable_teacher_ids
                .iter()
                .filter_map(|id| name(id, false))
                .collect();
            if names.is_empty() {
                names=assignments.iter().filter(|r|matches!(&r.teaching,Teaching::Subject{class_subject_id} if Some(class_subject_id)==event.class_subject_id.as_ref())).filter_map(|r|name(&r.teacher_id,true)).collect();
                names.sort();
                names.dedup();
            }
            if !names.is_empty() {
                event.teacher_name = Some(names.join(", "))
            }
        }
    }
    Ok(events)
}

fn selected(repo: &impl Calendar, actor: &Actor, id: Option<&YearId>) -> Result<AcademicYear> {
    if actor.year().zip(id).is_some_and(|(a, b)| a != b) {
        return Err(Error::Forbidden);
    }
    repo.school_years()?
        .into_iter()
        .find(|y| {
            y.school_id == actor.profile().school_id
                && match id {
                    Some(id) => y.id == *id,
                    None => y.status == "published",
                }
        })
        .ok_or(Error::Forbidden)
}
pub struct TeacherHistory {
    pub teacher: ActorId,
    pub year: YearId,
    pub class: Option<ClassId>,
    pub subject: Option<OfferingId>,
    pub days: Dates,
}
pub fn teacher_history(
    repo: &impl Calendar,
    session: &Session,
    q: TeacherHistory,
    now: Instant,
) -> Result<History> {
    let actor = &session.actor;
    if !matches!(actor.profile().kind, Kind::Staff | Kind::Teacher)
        || actor.profile().kind == Kind::Teacher && actor.profile().actor_id != q.teacher
        || repo.teachers(Some(&q.teacher))?.is_empty()
    {
        return Err(Error::Forbidden);
    }
    let year = selected(repo, actor, Some(&q.year))?;
    let mut history = q.days.history(&year, &repo.school_info()?.time_zone, now)?;
    if history.dates.start_date > history.dates.end_date {
        return Ok(history);
    }
    let (start, end) = history.dates.utc()?;
    let range = (
        day_start(start, &history.time_zone, false)?,
        day_start(end, &history.time_zone, false)?,
    );
    let groups = repo.classes()?;
    let mut events = build(repo, session, For::Teacher(&q.teacher), range, now)?;
    events.retain(|e| {
        e.ends_at <= now
            && e.starts_at >= range.0
            && e.starts_at < range.1
            && e.status.as_deref() != Some("cancelled")
            && q.class.as_ref().is_none_or(|id| *id == e.class_group_id)
            && q.subject
                .as_ref()
                .is_none_or(|id| Some(id) == e.class_subject_id.as_ref())
            && groups
                .iter()
                .any(|g| g.academic_year_id == q.year && g.id == e.class_group_id)
    });
    let ids: Vec<_> = events
        .iter()
        .filter(|e| e.kind == "lesson")
        .filter_map(|e| e.lesson_session_id.clone())
        .collect();
    let states = repo.lesson_states(&ids)?;
    for e in events {
        let state = if e.kind == "lesson" {
            states
                .iter()
                .find(|(id, _, _)| Some(id) == e.lesson_session_id.as_ref())
        } else {
            None
        };
        history.entries.push(HistoryEntry {
            event: Occurrence::Timetable(Box::new(e)),
            attendance: None,
            attendance_complete: state.map(|r| r.1),
            logbook_complete: state.map(|r| r.2),
        });
    }
    Ok(history.ordered())
}
pub fn student_history(
    repo: &impl Calendar,
    actor: &Actor,
    student: StudentId,
    year: &YearId,
    days: Dates,
    now: Instant,
) -> Result<History> {
    actor.require_child(&student)?;
    let year = selected(repo, actor, Some(year))?;
    let mut history = days.history(&year, &repo.school_info()?.time_zone, now)?;
    if history.dates.start_date > history.dates.end_date {
        return Ok(history);
    }
    let input = edaya_domain::home::Schedule {
        student_id: student.clone(),
        start_date: history.dates.start_date,
        end_date: history.dates.end_date,
    };
    let mut events = home::timetable_for_year(repo, actor, input, &year.id, now)?;
    events.retain(|e| e.status.as_deref() != Some("cancelled") && e.ends_at <= now);
    let ids: Vec<_> = events
        .iter()
        .filter(|e| e.kind == "lesson")
        .filter_map(|e| e.lesson_session_id.clone())
        .collect();
    let mut lesson_marks = std::collections::HashMap::new();
    for mark in repo.student_marks(&student, &year.id, history.dates, &ids)? {
        if let Some(id) = mark.lesson {
            lesson_marks.insert(id, mark.summary);
        } else {
            history.entries.push(HistoryEntry {
                event: Occurrence::Daily {
                    id: mark.id,
                    kind: "daily",
                    title: "",
                    starts_at: mark.date,
                    ends_at: mark.date,
                },
                attendance: Some(mark.summary),
                attendance_complete: None,
                logbook_complete: None,
            });
        }
    }
    for e in events {
        let summary = if e.kind == "lesson" {
            e.lesson_session_id
                .as_ref()
                .and_then(|id| lesson_marks.remove(id))
        } else {
            None
        };
        history.entries.push(HistoryEntry {
            event: Occurrence::Timetable(Box::new(e)),
            attendance: summary,
            attendance_complete: None,
            logbook_complete: None,
        });
    }
    Ok(history.ordered())
}

pub fn revise(
    repo: &impl crate::assessments::Assessments,
    actor: &Actor,
    command: Change,
    now: Instant,
) -> Result<LessonSession> {
    actor.require_staff(&actor.profile().school_id)?;
    let id = command.lesson_id()?;
    let info = repo.lesson(id)?;
    let class = repo.roster_class(&info.class_group_id)?;
    if !actor.class_access("TIMETABLE_MANAGE", &class)
        || actor.year().is_some_and(|y| *y != class.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    let scope = LessonScope {
        lessons: vec![id.clone()],
        classes: vec![],
        subjects: vec![],
    };
    let current = repo.sessions(&scope, None)?.pop().ok_or(Error::Forbidden)?;
    let revised = current.revise(command)?;
    let school = repo.school_info()?;
    let moved = current.starts_at != revised.starts_at
        || current.class_subject_id != revised.class_subject_id;
    if revised.school_id != school.id || revised.class_group_id != class.id {
        return Err(Error::Forbidden);
    }
    if (moved || current.ends_at != revised.ends_at)
        && school.enforce_schedule_conflicts
        && repo.conflict(&revised)?
    {
        return Err(Error::Conflict(
            "SCHEDULE_CONFLICT",
            "Scheduling conflict".into(),
        ));
    }
    let mut sheet = None;
    if moved {
        let program = repo.program(Some(&class.academic_year_id))?;
        let offering = program
            .offerings
            .iter()
            .find(|o| o.class_group_id == class.id && o.id == revised.class_subject_id)
            .ok_or(Error::Forbidden)?;
        if now <= revised.starts_at && !offering.is_offered {
            return Err(Error::Conflict(
                "CLASS_SUBJECT_NOT_OFFERED",
                "Disabled subjects cannot receive future lessons".into(),
            ));
        }
        let occurrence = attendance::Occurrence::Lesson {
            lesson_session_id: revised.id.clone(),
        };
        let mut row = match repo.sheet(&occurrence.key()?)? {
            Some(saved) => saved,
            None => attendance::Sheet::fresh(&class, &occurrence, revised.starts_at, now)?,
        };
        let mut before = repo.participants(
            &class.id,
            current.starts_at,
            Some(&current.class_subject_id),
        )?;
        let mut after = repo.participants(
            &class.id,
            revised.starts_at,
            Some(&revised.class_subject_id),
        )?;
        before.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        after.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        if row.submitted() && before != after
            || row
                .draft_entries
                .iter()
                .any(|e| !after.contains(&e.student_id))
            || repo
                .records(&row.id)?
                .iter()
                .any(|r| !after.contains(&r.entry.student_id))
        {
            return Err(Error::Conflict(
                "SUBJECT_ENROLLMENT_HISTORY_CONFLICT",
                "The new occurrence date or subject would contradict saved marks or attendance"
                    .into(),
            ));
        }
        row.version = row.version.checked_add(1).ok_or(Error::Storage)?;
        row.date = revised.starts_at;
        row.updated_at = now;
        sheet = Some(row)
    }
    repo.save_session(&revised, sheet.as_ref())?;
    if moved {
        crate::assessments::moved(repo, &class, &revised)?;
    }
    Ok(revised)
}
