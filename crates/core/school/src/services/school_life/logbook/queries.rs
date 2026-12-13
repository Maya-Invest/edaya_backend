use super::*;
use crate::domain::{
    academics::{catalog, teaching},
    people::staff,
};

pub fn page(
    repo: &impl Logbook,
    session: &Session,
    q: &PageQuery,
    before: Option<(Instant, LessonId)>,
) -> Result<Vec<Summary>> {
    if !matches!(q.view.as_str(), "recorded" | "all") {
        return Err(Error::Invalid("Invalid logbook view"));
    }
    let actor = &session.actor;
    let teaching = session.teaching.as_ref().ok_or(Error::Forbidden)?;
    if !teaching.offerings.contains(&q.class_subject_id)
        || !repo
            .teacher_offerings(from_ref(&q.class_subject_id))?
            .iter()
            .any(|s| {
                s.offering == q.class_subject_id
                    && s.class == q.class_group_id
                    && actor.year() == Some(&s.year)
            })
    {
        return Err(Error::Forbidden);
    }
    repo.summary_page(&actor.profile().school_id, q, before)
}

pub struct Curriculum {
    pub links: Vec<ChapterLink>,
    pub matters: Vec<Matter>,
    pub lessons: Vec<LessonSession>,
    pub entries: Vec<Entry>,
}
pub(crate) fn curriculum(
    repo: &impl Logbook,
    program: &Program,
    lessons: Vec<LessonSession>,
) -> Result<Curriculum> {
    let links = repo.chapter_links(
        &program
            .offerings
            .iter()
            .map(|o| o.id.clone())
            .collect::<Vec<_>>(),
    )?;
    let mut matters = repo.matters(
        &program
            .subjects
            .iter()
            .map(|s| s.id.clone())
            .collect::<Vec<_>>(),
    )?;
    matters.retain(|m| links.iter().any(|l| l.subject_matter_id == m.id));
    let mut entries = repo.progress(&lessons.iter().map(|s| s.id.clone()).collect::<Vec<_>>())?;
    entries.retain(|e| {
        links.iter().any(|l| {
            l.id == e.class_subject_matter_id
                && lessons.iter().any(|s| {
                    s.id == e.lesson_session_id && s.class_subject_id == l.class_subject_id
                })
        })
    });
    Ok(Curriculum {
        links,
        matters,
        lessons,
        entries,
    })
}
pub fn guardian(repo: &impl Logbook, actor: &Actor, q: Child, now: Instant) -> Result<Curriculum> {
    actor.require_child(&q.student_id)?;
    if actor.year() != Some(&q.academic_year_id)
        || !repo
            .relationship(&actor.profile().actor_id, &q.student_id)?
            .is_some_and(|r| r.school_id == actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    if !matches!(q.view.as_str(), "progress" | "logbook") {
        return Err(Error::Invalid("Invalid curriculum view"));
    }
    let mut program = repo.program(Some(&q.academic_year_id))?;
    program.offerings.retain(|o| o.id == q.class_subject_id);
    let offering = program.offerings.first().ok_or(Error::Forbidden)?;
    program.subjects.retain(|s| {
        s.id == offering.subject_id
            && s.school_id == actor.profile().school_id
            && s.academic_year_id == q.academic_year_id
    });
    if program.subjects.is_empty() {
        return Err(Error::Forbidden);
    }
    let mut windows = vec![];
    for e in repo.history(&q.student_id)?.into_iter().filter(|e| {
        e.student_id == q.student_id
            && e.academic_year_id == q.academic_year_id
            && e.class_group_id == offering.class_group_id
    }) {
        for choice in repo.selections(&e.id)?.into_iter().filter(|c| {
            c.class_subject_id == q.class_subject_id && c.student_class_enrollment_id == e.id
        }) {
            windows.push((e.enrolled_at, e.ended_at(), choice))
        }
    }
    let included = |at: Instant| {
        windows.iter().any(|(start, end, choice)| {
            *start <= at && end.is_none_or(|e| at < e) && choice.effective_at(at)
        })
    };
    if !included(now) {
        return Err(Error::Forbidden);
    }
    let lessons = if q.view == "logbook" {
        repo.sessions(&scope(vec![q.class_subject_id.clone()]), None)?
            .into_iter()
            .filter(|l| {
                l.class_subject_id == q.class_subject_id
                    && l.school_id == actor.profile().school_id
                    && l.class_group_id == offering.class_group_id
                    && included(l.starts_at)
            })
            .collect()
    } else {
        vec![]
    };
    curriculum(repo, &program, lessons)
}
pub fn chapters(repo: &impl Logbook, session: &Session) -> Result<Vec<Matter>> {
    let program = crate::services::academics::teaching::catalog_program(repo, session)?;
    repo.matters(
        &program
            .subjects
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
    )
}
pub fn links(repo: &impl Logbook, session: &Session) -> Result<Vec<ChapterLink>> {
    let program = crate::services::academics::teaching::catalog_program(repo, session)?;
    repo.chapter_links(
        &program
            .offerings
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
    )
}
fn visible(repo: &impl Logbook, session: &Session) -> Result<Program> {
    let mut program = crate::services::academics::teaching::program(repo, session)?;
    let classes = repo.classes()?;
    program.offerings.retain(|o| {
        classes.iter().any(|c| {
            o.class_group_id == c.id
                && [
                    "CLASS_LOGBOOK_READ",
                    "CLASS_LOGBOOK_MANAGE",
                    "CLASS_LOGBOOK_VALIDATE",
                ]
                .iter()
                .any(|key| session.actor.offering_access(key, c, o, None))
        })
    });
    program
        .subjects
        .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    Ok(program)
}
pub fn progress(repo: &impl Logbook, session: &Session) -> Result<Vec<Entry>> {
    if session.actor.profile().kind == Kind::Guardian {
        let program = crate::services::academics::teaching::catalog_program(repo, session)?;
        let lessons = crate::services::timetable::calendar::lessons(repo, session)?;
        return Ok(curriculum(repo, &program, lessons)?.entries);
    }
    let program = visible(repo, session)?;
    let lessons = repo.sessions(
        &scope(program.offerings.iter().map(|o| o.id.clone()).collect()),
        None,
    )?;
    Ok(curriculum(repo, &program, lessons)?.entries)
}
pub struct Instructors {
    pub staff: Vec<catalog::StaffMember>,
    pub teachers: Vec<teaching::Teacher>,
    pub teacher_assignments: Vec<teaching::Assignment>,
    pub staff_assignments: Vec<staff::Assignment>,
}
pub struct Book {
    pub program: Program,
    pub instructors: Instructors,
    pub curriculum: Curriculum,
}
pub fn instructors(
    repo: &impl Logbook,
    actor: &Actor,
    offerings: &[OfferingId],
) -> Result<Instructors> {
    actor.require_staff(&actor.profile().school_id)?;
    let mut teacher_assignments = repo.assignments(None, actor.year())?;
    teacher_assignments.retain(|a|matches!(&a.teaching,Teaching::Subject{class_subject_id} if offerings.contains(class_subject_id)));
    let mut staff_assignments = repo.responsibilities(None, actor.year())?;
    staff_assignments.retain(|a| {
        a.class_subject_id
            .as_ref()
            .is_some_and(|id| offerings.contains(id))
    });
    let mut teachers = repo.teachers(None)?;
    teachers.retain(|t| {
        t.school_id == actor.profile().school_id
            && teacher_assignments.iter().any(|a| a.teacher_id == t.id)
    });
    let mut staff = repo.members()?;
    staff.retain(|s| {
        s.school_id == actor.profile().school_id
            && staff_assignments.iter().any(|a| a.staff_id == s.id)
    });
    Ok(Instructors {
        teacher_assignments,
        teachers,
        staff_assignments,
        staff,
    })
}
pub fn book(repo: &impl Logbook, session: &Session, query: Group) -> Result<Book> {
    let actor = &session.actor;
    actor.require_staff(&actor.profile().school_id)?;
    let mut program = visible(repo, session)?;
    program.offerings.retain(|o| {
        o.class_group_id == query.class_group_id
            && query.class_subject_id.as_ref().is_none_or(|id| *id == o.id)
    });
    program
        .subjects
        .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    let ids = program
        .offerings
        .iter()
        .map(|o| o.id.clone())
        .collect::<Vec<_>>();
    let instructors = instructors(repo, actor, &ids)?;
    let lessons = repo
        .sessions(&scope(ids), None)?
        .into_iter()
        .filter(|l| {
            l.class_group_id == query.class_group_id && l.school_id == actor.profile().school_id
        })
        .collect();
    let curriculum = curriculum(repo, &program, lessons)?;
    Ok(Book {
        program,
        curriculum,
        instructors,
    })
}
pub fn subject_labels(
    repo: &impl Logbook,
    session: &Session,
    ids: &[OfferingId],
) -> Result<Vec<(OfferingId, ClassId, String)>> {
    session
        .actor
        .require_staff(&session.actor.profile().school_id)?;
    let p = crate::services::academics::teaching::program(repo, session)?;
    Ok(p.offerings
        .into_iter()
        .filter(|o| ids.contains(&o.id))
        .filter_map(|o| {
            Some((
                o.id,
                o.class_group_id,
                p.subjects
                    .iter()
                    .find(|s| s.id == o.subject_id)?
                    .name
                    .clone(),
            ))
        })
        .collect())
}
