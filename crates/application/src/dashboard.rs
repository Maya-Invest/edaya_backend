use crate::shell::StaffCatalog;
use edaya_authorization::{Actor, StudentScope};
use edaya_domain::{dashboard::*, *};

pub struct Access {
    pub students: StudentScope,
    pub attendance: StudentScope,
    pub enrollment: StudentScope,
    pub classes: Vec<ClassId>,
    pub staff: bool,
    pub reports: bool,
    pub finance: bool,
    pub discipline: bool,
    pub assessments: bool,
    pub grades: bool,
    pub calendar: bool,
    pub photos: bool,
}
pub trait Dashboard: StaffCatalog {
    fn snapshot(&self, query: &Request, at: Instant, access: Access) -> Result<Snapshot>;
}
pub fn overview(
    repo: &impl Dashboard,
    actor: &Actor,
    query: Request,
    now: Instant,
) -> Result<Overview> {
    actor.require_staff(&query.school_id)?;
    let year = &query.academic_year_id;
    let allows = |key| actor.school_for_year(key, year);
    if !allows("WORKSPACE_ACCESS")
        || actor.year().is_some_and(|y| y != year)
        || !repo
            .school_years()?
            .iter()
            .any(|y| y.id == *year && y.school_id == query.school_id)
    {
        return Err(Error::Forbidden);
    }
    if let Some(id) = &query.academic_period_id {
        if id.trim().is_empty() {
            return Err(Error::Invalid("Invalid academic period"));
        }
        let p = repo
            .periods()?
            .into_iter()
            .find(|p| p.id == *id && p.school_id == query.school_id)
            .ok_or(Error::Forbidden)?;
        if &p.academic_year_id != year {
            return Err(Error::Conflict(
                "OVERVIEW_PERIOD_YEAR_MISMATCH",
                "The overview period must belong to its academic year".into(),
            ));
        }
    }
    let classes = repo.classes()?;
    let access = Access {
        students: actor.student_scope("STUDENT_READ", year, &classes),
        attendance: actor.student_scope("ATTENDANCE_READ", year, &classes),
        enrollment: actor.student_scope("ENROLLMENT_READ", year, &classes),
        classes: classes
            .iter()
            .filter(|c| &c.academic_year_id == year && actor.class_access("CLASS_READ", c))
            .map(|c| c.id.clone())
            .collect(),
        staff: allows("STAFF_READ"),
        reports: allows("REPORT_CARD_READ"),
        finance: allows("PAYMENT_READ"),
        discipline: allows("DISCIPLINE_READ"),
        assessments: allows("ASSESSMENT_READ"),
        grades: allows("GRADE_READ"),
        calendar: allows("TIMETABLE_READ"),
        photos: allows("STUDENT_MANAGE") || allows("STUDENT_READ"),
    };
    let at = query
        .reference_date
        .map_or(now, |d| d.and_time(chrono::NaiveTime::MIN).and_utc());
    let mut snapshot = repo.snapshot(&query, at, access)?;
    snapshot.classes.sort_by(|a, b| {
        a.metrics
            .risk()
            .cmp(&b.metrics.risk())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(Overview {
        query,
        day: at.date_naive(),
        generated_at: now,
        snapshot,
    })
}
