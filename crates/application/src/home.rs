use crate::family::Catalog;
use edaya_authorization::Actor;
use edaya_domain::{home::*, participation::day_start, *};

pub struct Window {
    pub student: StudentId,
    pub year: YearId,
    pub start: Instant,
    pub end: Instant,
    pub now: Instant,
}
pub trait Home: Catalog {
    fn highlights(
        &self,
        profile: &Profile,
        range: &Window,
        class: Option<&ClassId>,
    ) -> Result<Highlights>;
    fn timetable(&self, range: &Window) -> Result<Vec<Event>>;
}

fn authorize(
    repo: &impl Home,
    actor: &Actor,
    q: Schedule,
    year: Option<&YearId>,
    now: Instant,
) -> Result<Window> {
    actor.require_child(&q.student_id)?;
    let school = repo.school_info()?;
    if school.id != actor.profile().school_id || actor.year().zip(year).is_some_and(|(a, b)| a != b)
    {
        return Err(Error::Forbidden);
    }
    let years = repo.school_years()?;
    let selected = actor
        .year()
        .or(year)
        .and_then(|id| years.iter().find(|y| &y.id == id))
        .or_else(|| {
            if actor.year().is_none() && year.is_none() {
                years.iter().find(|y| y.status == "published")
            } else {
                None
            }
        })
        .ok_or(Error::Forbidden)?;
    if selected.school_id != school.id {
        return Err(Error::Forbidden);
    }
    if q.end_date < q.start_date {
        return Err(Error::Invalid("Invalid timetable date range"));
    }
    let midnight = |day: chrono::NaiveDate| {
        day.and_hms_opt(0, 0, 0)
            .map(|time| time.and_utc())
            .ok_or(Error::Invalid("Invalid day"))
    };
    Ok(Window {
        student: q.student_id,
        year: selected.id.clone(),
        now,
        start: day_start(midnight(q.start_date)?, &school.time_zone, false)?,
        end: day_start(midnight(q.end_date)?, &school.time_zone, true)?,
    })
}
pub fn highlights(
    repo: &impl Home,
    actor: &Actor,
    q: Today,
    now: Instant,
) -> Result<(Highlights, Window)> {
    let selection = Schedule {
        student_id: q.student_id,
        start_date: q.day,
        end_date: q.day,
    };
    let window = authorize(repo, actor, selection, Some(&q.academic_year_id), now)?;
    let highlights = repo.highlights(actor.profile(), &window, q.class_group_id.as_ref())?;
    Ok((highlights, window))
}
pub fn today(
    repo: &impl Home,
    actor: &Actor,
    q: Today,
    now: Instant,
) -> Result<(Highlights, Option<Vec<Event>>)> {
    let (highlights, range) = highlights(repo, actor, q, now)?;
    let events = match repo.timetable(&range) {
        Ok(events) => Some(events),
        Err(Error::Storage) => None,
        Err(e) => return Err(e),
    };
    Ok((highlights, events))
}
pub fn timetable(repo: &impl Home, actor: &Actor, q: Schedule, now: Instant) -> Result<Vec<Event>> {
    repo.timetable(&authorize(repo, actor, q, None, now)?)
}
pub(crate) fn timetable_for_year(
    repo: &impl Home,
    actor: &Actor,
    q: Schedule,
    year: &YearId,
    now: Instant,
) -> Result<Vec<Event>> {
    repo.timetable(&authorize(repo, actor, q, Some(year), now)?)
}
