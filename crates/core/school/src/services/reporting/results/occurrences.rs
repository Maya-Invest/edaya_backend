use super::*;
use crate::domain::{read_models::home, school_life::attendance, timetable::calendar};

pub struct Occurrence {
    pub event: home::Event,
    pub record: Option<attendance::Record>,
    pub chapters: Vec<Chapter>,
    pub note: Option<String>,
    pub assessment: Option<grades::Sheet>,
    pub result: Option<exams::FamilyMark>,
}
fn lesson(repo: &impl Results, id: &LessonId) -> Result<Option<calendar::LessonSession>> {
    Ok(repo
        .sessions(
            &LessonScope {
                lessons: vec![id.clone()],
                classes: vec![],
                subjects: vec![],
            },
            None,
        )?
        .pop())
}
pub fn occurrence(
    repo: &impl Results,
    actor: &Actor,
    q: OccurrenceQuery,
    now: Instant,
) -> Result<Option<Occurrence>> {
    actor.require_child(&q.student_id)?;
    if actor.year().is_some_and(|y| y != &q.academic_year_id) {
        return Err(Error::Forbidden);
    }
    if q.kind
        .as_ref()
        .is_some_and(|k| !matches!(k.as_str(), "lesson" | "assessment"))
    {
        return Err(Error::Invalid("Invalid occurrence kind"));
    }
    let year = repo
        .school_years()?
        .into_iter()
        .find(|y| y.school_id == actor.profile().school_id && y.id == q.academic_year_id)
        .ok_or(Error::Forbidden)?;
    let lesson_id = LessonId::new(&q.occurrence_id)?;
    let session = lesson(repo, &lesson_id)?;
    let exam = repo
        .assessment(&q.occurrence_id)?
        .filter(|s| s.kind != grades::Category::Homework);
    let choose_exam =
        exam.is_some() && (session.is_none() || q.kind.as_deref() == Some("assessment"));
    let mut note = None;
    let mut assessment = None;
    let event = if let Some(s) = exam.filter(|_| choose_exam) {
        let (start, end, linked) = if let Some((start, end)) = s.starts_at.zip(s.ends_at) {
            (start, end, None)
        } else {
            let Some(id) = &s.lesson_session_id else {
                return Ok(None);
            };
            let Some(l) = lesson(repo, id)?.filter(|r| r.class_group_id == s.class_group_id) else {
                return Ok(None);
            };
            (l.starts_at, l.ends_at, Some(l.id))
        };
        let event = home::Event {
            id: s.id.clone(),
            class_group_id: s.class_group_id.clone(),
            class_subject_id: Some(s.class_subject_id.clone()),
            title: s.title.clone(),
            kind: "assessment".into(),
            starts_at: start,
            ends_at: end,
            lesson_session_id: linked,
            assessment_id: Some(s.id.clone()),
            room: None,
            subject_label: None,
            teacher_name: None,
            timetable_teacher_ids: vec![],
            status: None,
        };
        assessment = Some(s);
        event
    } else if let Some(l) = session {
        note = l.session_note.clone();
        l.event()
    } else {
        return Ok(None);
    };
    let zone = repo.school_info()?.time_zone;
    let history = event.ends_at <= now;
    if event.starts_at < day_start(year.start_date, &zone, false)?
        || event.starts_at >= day_start(year.end_date, &zone, true)?
        || history && event.status.as_deref() == Some("cancelled")
    {
        return Ok(None);
    }
    let prior = event
        .starts_at
        .checked_sub_signed(chrono::Duration::days(1))
        .ok_or(Error::Storage)?;
    let next = event
        .starts_at
        .checked_add_signed(chrono::Duration::days(1))
        .ok_or(Error::Storage)?;
    let start = day_start(prior, &zone, false)?;
    let end = day_start(next, &zone, true)?;
    if !repo.history(&q.student_id)?.iter().any(|e| {
        e.class_group_id == event.class_group_id
            && e.academic_year_id == year.id
            && e.enrolled_at < end
            && e.ended_at().is_none_or(|at| at > start)
    }) {
        return Ok(None);
    }
    let offer = event.class_subject_id.as_ref().ok_or(Error::Storage)?;
    let selected = repo
        .participants(&event.class_group_id, event.starts_at, Some(offer))?
        .contains(&q.student_id);
    let mut record = None;
    let mut evidence = false;
    if let Some(id) = &event.lesson_session_id
        && event.kind == "lesson"
    {
        let key = attendance::Occurrence::Lesson {
            lesson_session_id: id.clone(),
        }
        .key()?;
        if let Some(sheet) = repo.sheet(&key)? {
            record = crate::ports::school_life::Attendance::records(repo, &key)?
                .into_iter()
                .find(|r| r.entry.student_id == q.student_id);
            evidence = record.is_some() || sheet.roster_student_ids.contains(&q.student_id)
        }
    }
    if !selected && event.starts_at < now && !evidence {
        evidence = repo
            .evaluations(std::slice::from_ref(&event.class_group_id))?
            .iter()
            .any(|s| {
                s.marks_status == Stage::Submitted
                    && s.marks_review.roster_student_ids.contains(&q.student_id)
                    && if choose_exam {
                        s.id == event.id
                    } else {
                        s.lesson_session_id.as_ref() == Some(&lesson_id)
                    }
            })
    }
    if !(selected && (history || event.starts_at >= now) || evidence && event.starts_at < now) {
        return Ok(None);
    }
    let mut chapters = vec![];
    if event.kind == "lesson" {
        for row in repo.progress(std::slice::from_ref(&lesson_id))? {
            let name = if let Some(link) = repo
                .chapter_link(&row.class_subject_matter_id)?
                .filter(|l| l.class_subject_id == *offer)
            {
                repo.chapter(&link.subject_matter_id)?.map(|c| c.name)
            } else {
                None
            };
            chapters.push((name, row.completed, row.notes))
        }
    }
    let result = if assessment
        .as_ref()
        .is_some_and(|s| s.marks_status == Stage::Submitted)
    {
        exams::child_result(repo, actor, &q.student_id, &event.id)?
    } else {
        None
    };
    Ok(Some(Occurrence {
        event,
        record,
        note,
        chapters,
        assessment,
        result,
    }))
}
