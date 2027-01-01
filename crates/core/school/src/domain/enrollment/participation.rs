use crate::domain::academics::{catalog, teaching};
use crate::domain::*;
use chrono::TimeZone;
use chrono_tz::Tz;

/// School calendars store the printed date at UTC midnight. Teaching starts
/// at local midnight and ends just before the next local school day.
pub fn day_start(date: Instant, zone: &str, following: bool) -> Result<Instant> {
    let zone = zone
        .parse::<Tz>()
        .map_err(|_| Error::Invalid("Invalid school time zone"))?;
    let day = if following {
        date.date_naive()
            .succ_opt()
            .ok_or(Error::Invalid("Invalid calendar end"))?
    } else {
        date.date_naive()
    };
    let midnight = day
        .and_hms_opt(0, 0, 0)
        .ok_or(Error::Invalid("Invalid school day"))?;
    zone.from_local_datetime(&midnight)
        .earliest()
        .map(|time| time.to_utc())
        .ok_or(Error::Invalid("No local midnight for school day"))
}

/// The printed date of the school day that contains this moment.
pub fn school_day(now: Instant, zone: &str) -> Result<chrono::NaiveDate> {
    zone.parse::<Tz>()
        .map(|zone| now.with_timezone(&zone).date_naive())
        .map_err(|_| Error::Invalid("Invalid school time zone"))
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SelectionScope {
    Annual,
    Periods,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Automatic,
    Explicit,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeriodWindow {
    pub period_id: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub activated_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub starts_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub ends_at: Instant,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Participation {
    pub id: String,
    pub student_class_enrollment_id: EnrollmentId,
    pub class_subject_id: OfferingId,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub enrolled_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub ended_at: Option<Instant>,
    pub source: Source,
    pub scope: SelectionScope,
    pub periods: Vec<PeriodWindow>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub deleted_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_by: Option<ActorId>,
    #[serde(default)]
    pub revision: u32,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offering {
    pub id: OfferingId,
    pub subject_id: AcademicSubjectId,
    pub name: String,
    pub is_optional: bool,
    pub is_offered: bool,
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
    pub school_id: SchoolId,
}

impl Participation {
    pub fn overlaps(&self, at: Instant) -> bool {
        self.overlaps_until(at, Instant::MAX_UTC)
    }
    pub fn overlaps_until(&self, at: Instant, until: Instant) -> bool {
        let start = at.max(self.enrolled_at);
        let end = self.ended_at.unwrap_or(Instant::MAX_UTC).min(until);
        self.deleted_at.is_none()
            && start < end
            && (self.scope == SelectionScope::Annual
                || self
                    .periods
                    .iter()
                    .any(|p| start.max(p.starts_at).max(p.activated_at) < end.min(p.ends_at)))
    }
    pub fn close(&mut self, at: Instant, actor: &ActorId, now: Instant) -> Result<()> {
        if self.deleted_at.is_some() {
            return Ok(());
        }
        if at > now && self.enrolled_at < at {
            self.ended_at = Some(self.ended_at.map_or(at, |end| end.min(at)));
        } else {
            self.deleted_at = Some(now);
            self.deleted_by = Some(actor.clone());
        }
        self.revision = self.revision.checked_add(1).ok_or(Error::Storage)?;
        Ok(())
    }
    pub fn admit(
        id: String,
        placement: &Enrollment,
        offering: &Offering,
        bounds: (Instant, Instant),
        previous: Option<&Self>,
        now: Instant,
    ) -> Option<Self> {
        if !offering.is_offered || offering.is_optional != previous.is_some() {
            return None;
        }
        let mut start = placement.enrolled_at.max(bounds.0);
        let mut end = bounds.1;
        let mut scope = SelectionScope::Annual;
        let mut periods = vec![];
        let mut source = Source::Automatic;
        if let Some(old) = previous {
            start = start.max(old.enrolled_at);
            end = end.min(old.ended_at.unwrap_or(end));
            source = Source::Explicit;
            scope = old.scope.clone();
            periods = old
                .periods
                .iter()
                .filter(|p| p.ends_at > start)
                .cloned()
                .map(|mut p| {
                    p.activated_at = start.max(p.activated_at);
                    p
                })
                .collect();
            if scope == SelectionScope::Periods && periods.is_empty() {
                return None;
            }
        }
        if end <= start {
            return None;
        }
        Some(Self {
            id,
            student_class_enrollment_id: placement.id.clone(),
            class_subject_id: offering.id.clone(),
            enrolled_at: start,
            ended_at: Some(end),
            scope,
            periods,
            source,
            created_at: now,
            deleted_by: None,
            deleted_at: None,
            revision: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_calendar_handles_short_spring_day() {
        let day = "2026-03-08T00:00:00Z".parse().unwrap();
        let start = day_start(day, "America/Toronto", false).unwrap();
        let end = day_start(day, "America/Toronto", true).unwrap();
        assert_eq!(start, day + chrono::Duration::hours(5));
        assert_eq!((end - start).num_hours(), 23);
        assert_eq!(day_start(day, "Africa/Abidjan", false).unwrap(), day);
    }
}
pub use edaya_kernel::Dropped;
impl Participation {
    pub fn effective_at(&self, at: Instant) -> bool {
        self.deleted_at.is_none()
            && at >= self.enrolled_at
            && self.ended_at.is_none_or(|end| at < end)
            && (self.scope == SelectionScope::Annual
                || self
                    .periods
                    .iter()
                    .any(|p| at >= p.activated_at && at >= p.starts_at && at < p.ends_at))
    }
}
use catalog::Period;
use std::collections::BTreeMap;
#[derive(Serialize, Deserialize, Clone)]
#[serde(
    tag = "scope",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Choice {
    Annual,
    Periods { period_ids: Vec<String> },
    None,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeSelection {
    pub student_class_enrollment_id: EnrollmentId,
    pub class_subject_id: OfferingId,
    pub selection: Choice,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manage {
    pub request_id: String,
    pub operations: Vec<ChangeSelection>,
    pub expected_revisions: BTreeMap<String, u32>,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub enrollment_ids: Vec<String>,
    pub revisions: BTreeMap<String, u32>,
}
impl Manage {
    pub fn clean(&mut self) -> Result<()> {
        crate::domain::request_id(&mut self.request_id)?;
        if !(1..=500).contains(&self.operations.len()) {
            return Err(Error::Invalid("Invalid number of operations"));
        }
        for op in &mut self.operations {
            if let Choice::Periods { period_ids } = &mut op.selection {
                if !(1..=100).contains(&period_ids.len())
                    || period_ids.iter().any(|id| id.trim().is_empty())
                {
                    return Err(Error::Invalid("Invalid period selection"));
                }
                for id in period_ids {
                    *id = id.trim().into()
                }
            }
        }
        Ok(())
    }
}

pub struct SelectionWindow<'a> {
    pub year: &'a AcademicYear,
    pub placement: &'a Enrollment,
    pub offering: &'a teaching::ClassSubject,
    pub zone: &'a str,
    pub periods: &'a [Period],
}
pub enum SelectionDecision {
    Retain,
    Withdraw,
    Select(Participation),
}
impl SelectionWindow<'_> {
    pub fn decide(
        &self,
        choice: &Choice,
        previous: Option<&Participation>,
        now: Instant,
        id: impl FnOnce() -> String,
    ) -> Result<SelectionDecision> {
        if matches!(choice, Choice::None) {
            return Ok(SelectionDecision::Withdraw);
        }
        if !self.offering.is_offered {
            return Err(Error::Conflict(
                "SUBJECT_NOT_OFFERED",
                "This class does not offer the subject".into(),
            ));
        }
        let start =
            self.placement
                .enrolled_at
                .max(day_start(self.year.start_date, self.zone, false)?);
        let end = day_start(self.year.end_date, self.zone, true)?
            .min(self.placement.ended_at().unwrap_or(Instant::MAX_UTC));
        if now >= end {
            return Err(Error::Conflict(
                "SUBJECT_ENROLLMENT_PLACEMENT_CLOSED",
                "This class placement or academic year has ended".into(),
            ));
        }
        let mut periods = vec![];
        let scope = if let Choice::Periods { period_ids } = choice {
            let mut ids = period_ids.clone();
            ids.sort();
            if ids.windows(2).any(|p| p[0] == p[1]) {
                return Err(Error::Conflict(
                    "SUBJECT_ENROLLMENT_PERIOD_INVALID",
                    "Select each period only once".into(),
                ));
            }
            for period_id in ids {
                let period = self
                    .periods
                    .iter()
                    .find(|p| {
                        p.id == period_id
                            && p.school_id == self.year.school_id
                            && p.academic_year_id == self.year.id
                    })
                    .ok_or_else(|| {
                        Error::Conflict(
                            "SUBJECT_ENROLLMENT_PERIOD_INVALID",
                            "Periods must belong to the placement academic year".into(),
                        )
                    })?;
                let starts_at = day_start(period.start_date, self.zone, false)?;
                let ends_at = day_start(period.end_date, self.zone, true)?;
                let old =
                    previous.and_then(|p| p.periods.iter().find(|w| w.period_id == period_id));
                if old.is_none() && now.max(start).max(starts_at) >= end.min(ends_at) {
                    return Err(Error::Conflict(
                        "SUBJECT_ENROLLMENT_PERIOD_ENDED",
                        "Select a current or upcoming period within the class placement".into(),
                    ));
                }
                periods.push(PeriodWindow {
                    period_id,
                    activated_at: old.map_or(now, |w| w.activated_at),
                    starts_at,
                    ends_at,
                });
            }
            SelectionScope::Periods
        } else {
            SelectionScope::Annual
        };
        let same = previous.filter(|p| p.scope == scope);
        if same.is_some_and(|p| {
            p.periods.len() == periods.len()
                && p.periods
                    .iter()
                    .all(|old| periods.iter().any(|w| w.period_id == old.period_id))
        }) {
            return Ok(SelectionDecision::Retain);
        }
        let enrolled_at = start.max(same.map_or(now, |p| p.enrolled_at));
        if enrolled_at >= end {
            return Err(Error::Conflict(
                "SUBJECT_ENROLLMENT_DATE_INVALID",
                "Participation must stay within the class placement and academic year".into(),
            ));
        }
        Ok(SelectionDecision::Select(Participation {
            id: previous.map(|p| p.id.clone()).unwrap_or_else(id),
            student_class_enrollment_id: self.placement.id.clone(),
            class_subject_id: self.offering.id.clone(),
            enrolled_at,
            ended_at: Some(end),
            source: Source::Explicit,
            scope,
            periods,
            deleted_at: None,
            deleted_by: None,
            revision: previous
                .map(|p| p.revision.checked_add(1).ok_or(Error::Storage))
                .transpose()?
                .unwrap_or(0),
            created_at: previous.map_or(now, |p| p.created_at),
        }))
    }
}
pub fn today(now: Instant, zone: &str) -> Result<Instant> {
    let z = zone
        .parse::<Tz>()
        .map_err(|_| Error::Invalid("Invalid school time zone"))?;
    let date = now
        .with_timezone(&z)
        .date_naive()
        .and_time(chrono::NaiveTime::MIN)
        .and_utc();
    day_start(date, zone, false)
}
