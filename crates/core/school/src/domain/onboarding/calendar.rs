use super::*;

fn day(value: &str) -> Result<Instant> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .ok()
        .filter(|d| d.to_string() == value.trim())
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| d.and_utc())
        .ok_or_else(|| conflict("INVALID_ACADEMIC_DATE"))
}
impl CalendarDraft {
    pub fn build(
        &self,
        school: &SchoolId,
        now: Instant,
        id: impl Fn() -> String,
    ) -> Result<(AcademicYear, Vec<Period>)> {
        let start_date = day(&self.academic_year_start)?;
        let end_date = day(&self.academic_year_end)?;
        if end_date < start_date {
            return Err(conflict("INVALID_ACADEMIC_DATE"));
        }
        let year = AcademicYear {
            id: YearId::new(&id())?,
            school_id: school.clone(),
            name: self.academic_year_label.clone(),
            short_name: Some(academic::short_name(&self.academic_year_label, None)?),
            start_date,
            end_date,
            status: "published".into(),
            created_at: now,
        };
        let mut periods = Vec::new();
        let mut names = HashSet::new();
        for period in &self.periods {
            let start = day(&period.start)?;
            let end = day(&period.end)?;
            if !names.insert(&period.label) {
                return Err(conflict("ACADEMIC_CALENDAR_INVALID"));
            }
            if start < start_date || end > end_date || end < start {
                return Err(conflict("ACADEMIC_PERIOD_OUTSIDE_YEAR"));
            }
            periods.push(Period {
                id: id(),
                academic_year_id: year.id.clone(),
                school_id: school.clone(),
                name: period.label.clone(),
                short_name: Some(academic::short_name(&period.label, None)?),
                period_type: Some(self.period_type.clone()),
                start_date: start,
                end_date: end,
                is_published: true,
                created_at: now,
            });
        }
        periods.sort_by_key(|p| p.start_date);
        if periods.is_empty() || periods.windows(2).any(|p| p[0].end_date >= p[1].start_date) {
            return Err(conflict("ACADEMIC_CALENDAR_INVALID"));
        }
        Ok((year, periods))
    }
}
