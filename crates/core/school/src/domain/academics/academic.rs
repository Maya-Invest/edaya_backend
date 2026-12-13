use crate::domain::{
    academics::catalog::{Period, PeriodDefinition},
    enrollment::participation::{Participation, day_start},
    *,
};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

pub fn short_name(label: &str, explicit: Option<&str>) -> Result<String> {
    let source = explicit.unwrap_or(label);
    if source
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(Error::Invalid("Short name contains a control character"));
    }
    let normalized = source
        .nfc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut graphemes = normalized.graphemes(true);
    let name = graphemes.by_ref().take(32).collect::<String>();
    if name.is_empty() || explicit.is_some() && graphemes.next().is_some() {
        return Err(Error::Invalid(
            "A short name must contain 1 to 32 characters",
        ));
    }
    Ok(name.trim().to_owned())
}
fn check_range(name: &str, start: Instant, end: Instant) -> Result<()> {
    if name.trim().is_empty() || start > end {
        return Err(Error::Invalid("Invalid academic calendar entry"));
    }
    Ok(())
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    Year,
    Period,
    Definition,
}
pub enum Save {
    Year(AcademicYear),
    Period(Period),
    Definition(PeriodDefinition),
}
impl AcademicYear {
    pub fn lifecycle_only(&self, other: &Self) -> bool {
        self.school_id == other.school_id
            && self.id == other.id
            && self.name == other.name
            && self.start_date == other.start_date
            && self.end_date == other.end_date
            && self.created_at == other.created_at
    }
    pub fn validate_edit(
        &self,
        old: Option<&Self>,
        years: &[Self],
        periods: &[Period],
    ) -> Result<()> {
        check_range(&self.name, self.start_date, self.end_date)?;
        if !matches!(self.status.as_str(), "draft" | "published" | "archived") {
            return Err(Error::Invalid("Invalid academic year status"));
        }
        let Some(prev) = old else {
            if self.status != "draft" {
                return Err(Error::Conflict(
                    "ACADEMIC_YEAR_INVALID_STATUS",
                    "New academic years must be created with draft status".into(),
                ));
            }
            return Ok(());
        };
        if prev.status != self.status {
            if !matches!(
                (prev.status.as_str(), self.status.as_str()),
                ("draft", "published") | ("published", "archived")
            ) {
                return Err(Error::Conflict(
                    "ACADEMIC_YEAR_INVALID_STATUS_TRANSITION",
                    format!(
                        "Academic year status cannot transition from {} to {}",
                        prev.status, self.status
                    ),
                ));
            }
            if self.status == "published"
                && years
                    .iter()
                    .any(|y| y.status == "published" && y.id != self.id)
            {
                return Err(Error::Conflict(
                    "ACADEMIC_YEAR_ALREADY_PUBLISHED",
                    "Another academic year is already published".into(),
                ));
            }
        }
        prev.writable()?;
        if (self.start_date != prev.start_date || self.end_date != prev.end_date)
            && periods.iter().any(|p| {
                p.academic_year_id == self.id
                    && (p.start_date < self.start_date || p.end_date > self.end_date)
            })
        {
            return Err(Error::Conflict(
                "ACADEMIC_YEAR_EXCLUDES_PERIODS",
                "The year must include all its periods".into(),
            ));
        }
        Ok(())
    }
    pub fn writable(&self) -> Result<()> {
        if self.status == "archived" {
            return Err(Error::Conflict(
                "ACADEMIC_YEAR_ARCHIVED",
                "Archived academic years are read-only".into(),
            ));
        }
        Ok(())
    }
    pub fn bound_selection(
        &self,
        selection: &mut Participation,
        placement: &Enrollment,
        zone: &str,
    ) -> Result<()> {
        if placement.academic_year_id != self.id
            || placement.id != selection.student_class_enrollment_id
        {
            return Err(Error::Forbidden);
        }
        let start = day_start(self.start_date, zone, false)?
            .max(placement.enrolled_at)
            .max(selection.enrolled_at);
        let end = day_start(self.end_date, zone, true)?
            .min(placement.ended_at().unwrap_or(Instant::MAX_UTC));
        if end <= start {
            return Err(Error::Conflict(
                "ACADEMIC_YEAR_ENROLLMENT_CONFLICT",
                "The year must include existing enrollment activation dates".into(),
            ));
        }
        selection.enrolled_at = start;
        selection.ended_at = Some(end);
        selection.revision += 1;
        Ok(())
    }
}
impl Period {
    pub fn lifecycle_only(&self, other: &Self) -> bool {
        self.school_id == other.school_id
            && self.id == other.id
            && self.name == other.name
            && self.academic_year_id == other.academic_year_id
            && self.period_type == other.period_type
            && self.start_date == other.start_date
            && self.end_date == other.end_date
            && self.created_at == other.created_at
    }
    pub fn validate_edit(
        &self,
        old: Option<&Self>,
        year: &AcademicYear,
        periods: &[Self],
    ) -> Result<()> {
        check_range(&self.name, self.start_date, self.end_date)?;
        if self.id.trim().is_empty()
            || !matches!(
                self.period_type.as_deref(),
                None | Some("trimester" | "semester" | "other")
            )
        {
            return Err(Error::Invalid("Invalid period"));
        }
        if year.school_id != self.school_id || year.id != self.academic_year_id {
            return Err(Error::Forbidden);
        }
        year.writable()?;
        if old.is_some_and(|p| {
            p.school_id != self.school_id || p.academic_year_id != self.academic_year_id
        }) {
            return Err(Error::Conflict(
                "ACADEMIC_PERIOD_PARENT_IMMUTABLE",
                "A period cannot move to another school or year".into(),
            ));
        }
        if self.start_date < year.start_date || self.end_date > year.end_date {
            return Err(Error::Conflict(
                "ACADEMIC_PERIOD_OUTSIDE_YEAR",
                format!(
                    "Academic period {} must fit within academic year {}",
                    self.id, year.id
                ),
            ));
        }
        let range = |p: &Self| (p.start_date.date_naive(), p.end_date.date_naive());
        let (start, end) = range(self);
        if old.is_none_or(|p| range(p) != range(self))
            && periods.iter().any(|p| {
                p.academic_year_id == year.id
                    && p.id != self.id
                    && range(p).0 <= end
                    && range(p).1 >= start
            })
        {
            return Err(Error::Conflict(
                "ACADEMIC_PERIOD_OVERLAP",
                "Academic periods cannot overlap".into(),
            ));
        }
        Ok(())
    }
    pub fn reconcile(&self, selection: &mut Participation, zone: &str) -> Result<()> {
        for w in &mut selection.periods {
            if w.period_id == self.id {
                w.starts_at = day_start(self.start_date, zone, false)?;
                w.ends_at = day_start(self.end_date, zone, true)?;
            }
        }
        selection.revision += 1;
        Ok(())
    }
}
impl PeriodDefinition {
    pub fn validate_times(&self) -> Result<()> {
        if self.id.trim().is_empty()
            || self.name.trim().is_empty()
            || self.order == 0
            || !matches!(
                self.day_of_week.as_str(),
                "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday"
            )
            || self.start_time >= self.end_time
            || [&self.start_time, &self.end_time]
                .iter()
                .any(|s| s.len() != 5 || chrono::NaiveTime::parse_from_str(s, "%H:%M").is_err())
        {
            return Err(Error::Invalid("Invalid period definition"));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suggested_names_count_graphemes_and_explicit_ones_never_truncate() {
        let label = "👩🏽‍🏫".repeat(32);
        assert_eq!(
            short_name(&(label.clone() + "xyz"), None),
            Ok(label.clone())
        );
        assert!(short_name("", Some(&(label + "x"))).is_err());
        assert!(short_name("class", Some("A\nB")).is_err());
        assert_eq!(
            short_name("  E\u{301}cole  publique ", None).unwrap(),
            "École publique"
        );
    }
    #[test]
    fn first_and_last_days_are_inclusive() {
        let school = SchoolId::new("s").unwrap();
        let start: Instant = "2026-01-01T00:00:00Z".parse().unwrap();
        let end: Instant = "2026-10-31T00:00:00Z".parse().unwrap();
        let year = AcademicYear {
            id: YearId::new("y").unwrap(),
            school_id: school.clone(),
            name: "Y".into(),
            short_name: None,
            start_date: start,
            end_date: end,
            status: "published".into(),
            created_at: start,
        };
        let p = Period {
            id: "p".into(),
            school_id: school,
            academic_year_id: year.id.clone(),
            name: "A".into(),
            short_name: None,
            period_type: None,
            start_date: start,
            end_date: start,
            is_published: false,
            created_at: start,
        };
        let mut q = Period {
            id: "q".into(),
            start_date: start + chrono::Duration::hours(12),
            end_date: end,
            ..p.clone()
        };
        assert!(matches!(
            q.validate_edit(None, &year, std::slice::from_ref(&p)),
            Err(Error::Conflict("ACADEMIC_PERIOD_OVERLAP", _))
        ));
        q.start_date = start + chrono::Duration::days(1);
        assert!(q.validate_edit(None, &year, &[p]).is_ok())
    }
}
