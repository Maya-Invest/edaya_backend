use crate::domain::people::family;
use crate::domain::{
    academics::teaching::{Assignment, AssignmentStatus, Teaching},
    school_life::CalendarEntry,
    timetable::calendar::{LessonSession, Status},
    *,
};
use chrono::{Datelike, Duration, NaiveDate, NaiveTime};
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Resource {
    pub id: String,
    pub school_id: SchoolId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capacity: Option<u32>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Allocation {
    pub id: String,
    pub resource_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lesson_session_id: Option<LessonId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assessment_id: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Absence {
    pub id: String,
    pub teacher_id: ActorId,
    pub academic_year_id: YearId,
    pub recurrence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_of_week: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_time: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub effective_from: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub effective_until: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub starts_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub ends_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default = "family::enabled")]
    pub is_active: bool,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Schedule {
    pub id: String,
    pub school_id: SchoolId,
    pub class_group_id: ClassId,
    #[serde(default = "lesson")]
    pub schedule_kind: String,
    pub class_subject_id: OfferingId,
    pub title: String,
    pub is_recurring: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day_of_week: Option<String>,
    pub start_time: String,
    pub end_time: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub specific_date: Option<Instant>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Save {
    pub schedule: Schedule,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub materialize: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Materialize {
    pub schedule_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Query {
    pub academic_year_id: YearId,
    pub class_group_id: ClassId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_id: Option<String>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
}

fn lesson() -> String {
    "lesson".into()
}
const BAD: Error = Error::Invalid("Invalid timetable entry");
const DAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
pub fn weekday(day: NaiveDate) -> &'static str {
    DAYS[day.weekday().num_days_from_monday() as usize]
}
fn clock(value: &str) -> Result<NaiveTime> {
    if value.len() != 5 {
        return Err(BAD);
    }
    NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| BAD)
}
pub fn times(day: NaiveDate, start: &str, end: &str) -> Result<(Instant, Instant)> {
    let a = day.and_time(clock(start)?).and_utc();
    let b = day.and_time(clock(end)?).and_utc();
    if a >= b {
        return Err(BAD);
    }
    Ok((a, b))
}
pub fn blocked(events: &[CalendarEntry], c: &Class, day: NaiveDate) -> bool {
    events.iter().any(|e| {
        e.is_non_school_day
            && e.school_id == c.school_id
            && e.academic_year_id == c.academic_year_id
            && e.start_date.date_naive() <= day
            && day <= e.end_date.date_naive()
            && match e.scope_kind.as_str() {
                "school" => true,
                "class_group" => e.scope_id.as_deref() == Some(c.id.as_str()),
                "grade_level" => e.scope_id.as_deref() == Some(c.grade_level_id.as_str()),
                _ => false,
            }
    })
}
impl Resource {
    pub fn clean(&mut self) -> Result<()> {
        self.id = self.id.trim().into();
        self.description = self
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if self.id.is_empty()
            || self.name.trim().is_empty()
            || self.capacity == Some(0)
            || !matches!(
                self.kind.as_str(),
                "location" | "equipment" | "vehicle" | "other"
            )
        {
            return Err(BAD);
        }
        Ok(())
    }
}
impl Allocation {
    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty()
            || self.resource_id.trim().is_empty()
            || self
                .assessment_id
                .as_ref()
                .is_some_and(|s| s.trim().is_empty())
            || [
                self.class_group_id.is_some(),
                self.lesson_session_id.is_some(),
                self.assessment_id.is_some(),
            ]
            .into_iter()
            .filter(|v| *v)
            .count()
                != 1
        {
            return Err(BAD);
        }
        Ok(())
    }
    pub fn check(
        &self,
        other: &Self,
        proposed: &Reservation,
        previous: &Reservation,
    ) -> Result<()> {
        let code = if (self.class_group_id.is_some() || other.class_group_id.is_some())
            && proposed.class != previous.class
            || self.class_group_id.is_some() && self.class_group_id == other.class_group_id
        {
            "RESOURCE_ALREADY_ASSIGNED_TO_CLASS"
        } else if self.lesson_session_id.is_some()
            && self.lesson_session_id == other.lesson_session_id
        {
            "RESOURCE_ALREADY_ASSIGNED_TO_LESSON_SESSION"
        } else if self.assessment_id.is_some() && self.assessment_id == other.assessment_id {
            "RESOURCE_ALREADY_ASSIGNED_TO_ASSESSMENT"
        } else if proposed
            .interval
            .zip(previous.interval)
            .is_some_and(|((a, b), (x, y))| a < y && x < b)
        {
            "RESOURCE_ALREADY_ASSIGNED_OVERLAPPING"
        } else {
            return Ok(());
        };
        Err(Error::Conflict(
            code,
            format!("Resource {} is already assigned", self.resource_id),
        ))
    }
}
pub struct Reservation {
    pub class: ClassId,
    pub interval: Option<(Instant, Instant)>,
}
impl Absence {
    pub fn validate(&mut self, year: &AcademicYear) -> Result<()> {
        self.reason = self.reason.as_ref().map(|s| s.trim().into());
        if self.id.trim().is_empty()
            || self.reason.as_ref().is_some_and(|r| r.is_empty())
            || self
                .day_of_week
                .as_ref()
                .is_some_and(|s| !DAYS.contains(&s.as_str()))
        {
            return Err(BAD);
        }
        for t in [&self.start_time, &self.end_time].into_iter().flatten() {
            clock(t)?;
        }
        let (start, end) = match self.recurrence.as_str() {
            "weekly" => {
                let from = self.effective_from.ok_or(BAD)?;
                let to = self.effective_until.ok_or(BAD)?;
                if self.day_of_week.is_none() || from > to {
                    return Err(BAD);
                }
                times(
                    from.date_naive(),
                    self.start_time.as_deref().ok_or(BAD)?,
                    self.end_time.as_deref().ok_or(BAD)?,
                )?;
                (from, to)
            }
            "one_off" => self
                .starts_at
                .zip(self.ends_at)
                .filter(|(a, b)| a < b)
                .ok_or(BAD)?,
            _ => return Err(BAD),
        };
        if end <= year.start_date
            || start
                >= year
                    .end_date
                    .checked_add_signed(Duration::days(1))
                    .ok_or(BAD)?
        {
            return Err(Error::Conflict(
                "TEACHER_UNAVAILABILITY_OUTSIDE_ACADEMIC_YEAR",
                "Teacher unavailability must intersect its academic year".into(),
            ));
        }
        Ok(())
    }
    pub fn overlaps(&self, a: Instant, b: Instant) -> bool {
        if !self.is_active || a >= b {
            return false;
        }
        if self.recurrence == "one_off" {
            return self
                .starts_at
                .zip(self.ends_at)
                .is_some_and(|(x, y)| x < b && a < y);
        }
        let (Some(min), Some(max), Some(start), Some(end)) = (
            self.effective_from,
            self.effective_until,
            &self.start_time,
            &self.end_time,
        ) else {
            return false;
        };
        let mut day = a.date_naive().max(min.date_naive());
        while day <= max.date_naive().min(b.date_naive()) {
            if self.day_of_week.as_deref() == Some(weekday(day))
                && times(day, start, end).is_ok_and(|(x, y)| x < b && a < y)
            {
                return true;
            }
            let Some(next) = day.succ_opt() else { break };
            day = next;
        }
        false
    }
}
pub fn teachers(
    assignments: &[Assignment],
    offering: &OfferingId,
    start: Instant,
    end: Instant,
) -> Vec<ActorId> {
    let mut rows = vec![];
    for v in assignments {
        if v.status == AssignmentStatus::Active
            && matches!(&v.teaching,Teaching::Subject{class_subject_id} if class_subject_id==offering)
            && v.starts_at.is_none_or(|a| a < end)
            && v.ends_at.is_none_or(|b| start < b)
            && !rows.contains(&v.teacher_id)
        {
            rows.push(v.teacher_id.clone())
        }
    }
    rows
}
impl Schedule {
    pub fn clean(&mut self) -> Result<()> {
        self.id = self.id.trim().into();
        self.title = self.title.trim().into();
        if self.id.is_empty()
            || self.schedule_kind != "lesson"
            || self.title.is_empty()
            || self.is_recurring && self.day_of_week.is_none()
            || !self.is_recurring && self.specific_date.is_none()
            || self
                .day_of_week
                .as_ref()
                .is_some_and(|s| !DAYS.contains(&s.as_str()))
            || clock(&self.start_time)? >= clock(&self.end_time)?
        {
            return Err(BAD);
        }
        Ok(())
    }
    pub fn days(
        &self,
        year: &AcademicYear,
        c: &Class,
        events: &[CalendarEntry],
    ) -> Result<Vec<NaiveDate>> {
        let mut day = year.start_date.date_naive();
        let until = year.end_date.date_naive();
        let mut result = vec![];
        while day <= until {
            let matches = if self.is_recurring {
                self.day_of_week.as_deref() == Some(weekday(day))
            } else {
                self.specific_date.is_some_and(|v| v.date_naive() == day)
            };
            if matches && !blocked(events, c, day) {
                result.push(day)
            }
            day = day.succ_opt().ok_or(BAD)?;
        }
        Ok(result)
    }
    pub fn occurrence(
        &self,
        day: NaiveDate,
        label: &str,
        assignments: &[Assignment],
        at: Instant,
    ) -> Result<LessonSession> {
        let (starts_at, ends_at) = times(day, &self.start_time, &self.end_time)?;
        Ok(LessonSession {
            id: LessonId::new(&format!("{}:{day}", self.id))?,
            school_id: self.school_id.clone(),
            class_group_id: self.class_group_id.clone(),
            schedule_id: Some(self.id.clone()),
            timetable_generated: false,
            timetable_teacher_ids: teachers(
                assignments,
                &self.class_subject_id,
                starts_at,
                ends_at,
            ),
            class_subject_id: self.class_subject_id.clone(),
            status: Status::Pending,
            is_exception: false,
            starts_at,
            ends_at,
            display_label: label.into(),
            session_note: None,
            created_at: at,
        })
    }
}
