use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub date: NaiveDate,
    pub week_key: NaiveDate,
    pub weekly_index: usize,
    pub period_definition_id: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub starts_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub ends_at: Instant,
}
pub fn unknown() -> Error {
    Error::Conflict(
        "TIMETABLE_SCOPE_NOT_FOUND",
        "Class group or academic year was not found".into(),
    )
}
pub fn validate(year: &AcademicYear, dates: Dates, group: &Class) -> Result<()> {
    if dates.start_date > dates.end_date {
        return Err(Error::Conflict(
            "INVALID_TIMETABLE_RANGE",
            "startDate must not be after endDate".into(),
        ));
    }
    if group.school_id != year.school_id {
        return Err(unknown());
    }
    if group.academic_year_id != year.id {
        return Err(Error::Conflict(
            "CLASS_GROUP_ACADEMIC_YEAR_MISMATCH",
            "Class group does not belong to the selected academic year".into(),
        ));
    }
    if dates.start_date < year.start_date.date_naive()
        || dates.end_date > year.end_date.date_naive()
    {
        return Err(Error::Conflict(
            "TIMETABLE_RANGE_OUTSIDE_ACADEMIC_YEAR",
            "Timetable range must be inside the academic year".into(),
        ));
    }
    Ok(())
}
pub(super) fn monday(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}
#[derive(Serialize, Deserialize)]
pub struct Grid {
    pub periods: Vec<PeriodDefinition>,
    pub events: Vec<CalendarEntry>,
}
impl Grid {
    pub fn build(
        mut periods: Vec<PeriodDefinition>,
        events: Vec<CalendarEntry>,
        y: &AcademicYear,
        exclude_breaks: bool,
    ) -> Self {
        periods.retain(|v| {
            v.school_id == y.school_id
                && v.academic_year_id == y.id
                && v.is_teaching_slot
                && !(v.is_break && exclude_breaks)
        });
        periods.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        Self { periods, events }
    }
    pub fn cells(&self, c: Option<&Class>, dates: Dates) -> Result<Vec<Cell>> {
        let mut cells = vec![];
        let mut day = dates.start_date;
        let mut last = None;
        let mut index = 0;
        while day <= dates.end_date {
            let week_key = monday(day);
            if last != Some(week_key) {
                last = Some(week_key);
                index = 0
            }
            if c.is_none_or(|v| !scheduling::blocked(&self.events, v, day)) {
                for p in self
                    .periods
                    .iter()
                    .filter(|v| v.day_of_week == scheduling::weekday(day))
                {
                    let (starts_at, ends_at) = scheduling::times(day, &p.start_time, &p.end_time)?;
                    cells.push(Cell {
                        date: day,
                        week_key,
                        weekly_index: index,
                        period_definition_id: p.id.clone(),
                        starts_at,
                        ends_at,
                    });
                    index += 1;
                }
            }
            day = day.succ_opt().ok_or_else(unknown)?;
        }
        Ok(cells)
    }
    pub(super) fn slots(&self, lesson: &LessonSession) -> usize {
        let day = lesson.starts_at.date_naive();
        self.periods
            .iter()
            .filter(|p| {
                p.day_of_week == scheduling::weekday(day)
                    && scheduling::times(day, &p.start_time, &p.end_time)
                        .is_ok_and(|(a, b)| a < lesson.ends_at && lesson.starts_at < b)
            })
            .count()
            .max(1)
    }
}
