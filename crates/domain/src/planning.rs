//! Workload, period grids and placement constraints shared by class and school generation.
use crate::{
    calendar::{Dates, LessonSession, Status},
    catalog::PeriodDefinition,
    scheduling::{self, Absence},
    school_life::CalendarEntry,
    teaching::{Assignment, AssignmentStatus, Program, Teacher, Teaching},
    *,
};
use chrono::{Datelike, Duration, NaiveDate};
use std::collections::{BTreeMap, HashMap, HashSet};

type Overrides = HashMap<String, u32>;
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enforce_workload_fulfillment: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_break_slots: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_day_gap_same_subject: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_period_definition_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_unassigned_teacher_placements: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_homeroom_teacher_fallback: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Parameters {
    #[serde(default)]
    pub periods_per_week_by_class_subject_id: Overrides,
    #[serde(default)]
    pub min_period_span_by_class_subject_id: Overrides,
    #[serde(default)]
    pub max_period_span_by_class_subject_id: Overrides,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Generate {
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_ids: Option<Vec<ClassId>>,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    #[serde(default)]
    pub placement_parameters: Parameters,
    #[serde(default)]
    pub options: Options,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub date: NaiveDate,
    pub week_key: NaiveDate,
    pub weekly_index: usize,
    pub period_definition_id: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub starts_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub ends_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub class_subject_id: OfferingId,
    pub display_label: String,
    pub teacher_ids: Vec<ActorId>,
    pub cell: Cell,
    pub span: usize,
    pub cells: Vec<Cell>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Unmet {
    pub class_subject_id: OfferingId,
    pub week_key: NaiveDate,
    pub required: usize,
    pub placed: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    pub class_group_id: ClassId,
    pub sessions: Vec<LessonSession>,
    pub placements: Vec<Placement>,
    pub unmet_workloads: Vec<Unmet>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timetable {
    pub academic_year_id: YearId,
    pub class_groups: Vec<Planned>,
    pub skipped_class_group_ids: Vec<ClassId>,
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
fn monday(day: NaiveDate) -> NaiveDate {
    day - Duration::days(day.weekday().num_days_from_monday() as i64)
}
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
    fn slots(&self, lesson: &LessonSession) -> usize {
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
pub struct Settings {
    pub weekly: bool,
    pub strict: bool,
    pub exclude_breaks: bool,
    gap: u32,
    preferred: HashSet<String>,
    allow_unassigned: bool,
    fallback: bool,
    min: usize,
    max: usize,
}
impl Generate {
    pub fn dates(&self) -> Dates {
        Dates {
            start_date: self.start_date,
            end_date: self.end_date,
        }
    }
    pub fn settings(&self, school: &School) -> Result<Settings> {
        let o = &self.options;
        let mode = o
            .generation_mode
            .as_ref()
            .unwrap_or(&school.timetable_generation_mode);
        let p = &self.placement_parameters;
        if !matches!(mode.as_str(), "free" | "weekly")
            || [
                &p.min_period_span_by_class_subject_id,
                &p.max_period_span_by_class_subject_id,
                &p.periods_per_week_by_class_subject_id,
            ]
            .iter()
            .any(|m| m.values().any(|&v| v == 0))
        {
            return Err(Error::Invalid("Invalid timetable options"));
        }
        Ok(Settings {
            weekly: mode == "weekly",
            strict: o
                .enforce_workload_fulfillment
                .unwrap_or(school.timetable_enforce_workload_fulfillment),
            exclude_breaks: o
                .exclude_break_slots
                .unwrap_or(school.timetable_exclude_break_slots),
            gap: o
                .min_day_gap_same_subject
                .unwrap_or(school.timetable_min_day_gap_same_subject),
            preferred: o
                .preferred_period_definition_ids
                .as_ref()
                .unwrap_or(&school.timetable_preferred_period_definition_ids)
                .iter()
                .cloned()
                .collect(),
            allow_unassigned: o
                .allow_unassigned_teacher_placements
                .unwrap_or(school.timetable_allow_unassigned_teacher_placements),
            fallback: o
                .use_homeroom_teacher_fallback
                .unwrap_or(school.timetable_use_homeroom_teacher_fallback),
            min: school.timetable_min_period_span.max(1) as usize,
            max: school.timetable_max_period_span.max(1) as usize,
        })
    }
}
struct Demand {
    id: OfferingId,
    group: ClassId,
    teachers: Vec<ActorId>,
    label: String,
    count: usize,
    min: usize,
    max: usize,
}
pub struct Input {
    pub grid: Grid,
    pub settings: Settings,
    pub command: Generate,
    pub groups: Vec<Class>,
    pub program: Program,
    pub assignments: Vec<Assignment>,
    pub teachers: Vec<Teacher>,
    pub absences: Vec<Absence>,
    pub lessons: Vec<LessonSession>,
    pub assessments: Vec<assessments::Sheet>,
}
impl Input {
    fn demands(&self, c: &Class) -> Result<Vec<Demand>> {
        let (start, end) = self.command.dates().utc()?;
        let p = &self.command.placement_parameters;
        let mut rows = vec![];
        for o in self
            .program
            .offerings
            .iter()
            .filter(|v| v.class_group_id == c.id && v.is_offered)
        {
            let subject = self
                .program
                .subjects
                .iter()
                .find(|v| v.id == o.subject_id)
                .ok_or_else(unknown)?;
            let mut teachers = scheduling::teachers(&self.assignments, &o.id, start, end);
            if teachers.is_empty() && self.settings.fallback {
                for a in &self.assignments {
                    if a.status == AssignmentStatus::Active
                        && a.academic_year_id == c.academic_year_id
                        && matches!(&a.teaching,Teaching::Homeroom{class_group_id} if *class_group_id==c.id)
                        && a.starts_at.is_none_or(|v| v <= start)
                        && a.ends_at.is_none_or(|v| v >= end)
                        && self.teachers.iter().any(|v| {
                            v.id == a.teacher_id && v.is_active && v.school_id == c.school_id
                        })
                        && !teachers.contains(&a.teacher_id)
                    {
                        teachers.push(a.teacher_id.clone())
                    }
                }
            }
            if teachers.is_empty() && !self.settings.allow_unassigned {
                return Err(Error::Conflict(
                    "TIMETABLE_TEACHER_ASSIGNMENT_REQUIRED",
                    format!("Class subject {} has no active teacher assignment", o.id),
                ));
            }
            let pref = |map: &Overrides, a: Option<u32>, b: Option<u32>| {
                map.get(o.id.as_str())
                    .copied()
                    .or(a.filter(|n| *n > 0))
                    .or(b.filter(|n| *n > 0))
                    .map(|n| n as usize)
            };
            let w = &o.workload;
            let defaults = &subject.workload;
            let count = pref(
                &p.periods_per_week_by_class_subject_id,
                w.periods_per_week,
                defaults.periods_per_week,
            )
            .or_else(|| {
                w.coefficient
                    .filter(|v| *v > 0.)
                    .map(|v| (v.round() as usize).saturating_add(1).max(2))
            })
            .ok_or_else(|| {
                Error::Conflict(
                    "TIMETABLE_WORKLOAD_REQUIRED",
                    format!("Class subject {} has no valid periodsPerWeek", subject.name),
                )
            })?;
            let min = pref(
                &p.min_period_span_by_class_subject_id,
                w.min_period_span,
                defaults.min_period_span,
            )
            .unwrap_or(self.settings.min);
            let max = pref(
                &p.max_period_span_by_class_subject_id,
                w.max_period_span,
                defaults.max_period_span,
            )
            .unwrap_or(self.settings.max)
            .max(min);
            rows.push(Demand {
                id: o.id.clone(),
                group: c.id.clone(),
                teachers,
                label: subject.name.clone(),
                count,
                min,
                max,
            });
        }
        Ok(rows)
    }
}
#[derive(Clone)]
struct Busy {
    group: Option<ClassId>,
    teachers: Vec<ActorId>,
    start: Instant,
    end: Instant,
}
#[derive(Default, Clone)]
struct Occupancy {
    intervals: HashMap<NaiveDate, Vec<Busy>>,
    counts: HashMap<(OfferingId, NaiveDate), usize>,
    dates: HashMap<OfferingId, Vec<NaiveDate>>,
}
impl Occupancy {
    fn block(&mut self, v: Busy) {
        let mut day = v.start.date_naive();
        while day <= v.end.date_naive() {
            self.intervals.entry(day).or_default().push(v.clone());
            if let Some(next) = day.succ_opt() {
                day = next
            } else {
                break;
            }
        }
    }
    fn available(&self, d: &Demand, start: Instant, end: Instant) -> bool {
        self.intervals.get(&start.date_naive()).is_none_or(|rows| {
            !rows.iter().any(|r| {
                r.start < end
                    && start < r.end
                    && (r.group.as_ref() == Some(&d.group)
                        || d.teachers.iter().any(|id| r.teachers.contains(id)))
            })
        })
    }
    fn compatible(&self, d: &Demand, cells: &[Cell], gap: u32) -> bool {
        let first = &cells[0];
        !self.dates.get(&d.id).is_some_and(|dates| {
            dates
                .iter()
                .any(|day| (first.date - *day).num_days().abs() < gap as i64)
        }) && cells
            .iter()
            .all(|v| self.available(d, v.starts_at, v.ends_at))
    }
    fn credit(&mut self, id: &OfferingId, day: NaiveDate, count: usize) {
        *self.counts.entry((id.clone(), monday(day))).or_default() += count;
        self.dates.entry(id.clone()).or_default().push(day);
    }
    fn placed(&self, d: &Demand, week: NaiveDate) -> usize {
        self.counts
            .get(&(d.id.clone(), week))
            .copied()
            .unwrap_or_default()
    }
    fn add(&mut self, group: &ClassId, p: &Placement) {
        self.credit(&p.class_subject_id, p.cell.date, p.span);
        for cell in &p.cells {
            self.block(Busy {
                group: Some(group.clone()),
                teachers: p.teacher_ids.clone(),
                start: cell.starts_at,
                end: cell.ends_at,
            })
        }
    }
}
impl Input {
    fn fixed(&self) -> Result<Occupancy> {
        let mut table = Occupancy::default();
        let (a, b) = self.command.dates().utc()?;
        for v in &self.lessons {
            if v.ends_at <= a || v.starts_at >= b {
                continue;
            }
            let mut teachers = vec![];
            if v.status != Status::Cancelled {
                table.credit(
                    &v.class_subject_id,
                    v.starts_at.date_naive(),
                    self.grid.slots(v),
                );
                teachers = scheduling::teachers(
                    &self.assignments,
                    &v.class_subject_id,
                    v.starts_at,
                    v.ends_at,
                );
                for id in &v.timetable_teacher_ids {
                    if !teachers.contains(id) {
                        teachers.push(id.clone())
                    }
                }
            }
            // A cancelled lesson still reserves the empty interval for that class.
            table.block(Busy {
                group: Some(v.class_group_id.clone()),
                teachers,
                start: v.starts_at,
                end: v.ends_at,
            });
        }
        for s in &self.assessments {
            if let Some((start, end)) = s.starts_at.zip(s.ends_at)
                && s.kind != assessments::Category::Homework
                && start < b
                && a < end
            {
                table.block(Busy {
                    group: Some(s.class_group_id.clone()),
                    teachers: scheduling::teachers(
                        &self.assignments,
                        &s.class_subject_id,
                        start,
                        end,
                    ),
                    start,
                    end,
                });
            }
        }
        for r in self.absences.iter().filter(|v| v.is_active) {
            let mut record = |start, end| {
                table.block(Busy {
                    group: None,
                    teachers: vec![r.teacher_id.clone()],
                    start,
                    end,
                })
            };
            if let Some((start, end)) = r.starts_at.zip(r.ends_at)
                && r.recurrence == "one_off"
                && start < b
                && a < end
            {
                record(start.max(a), end.min(b))
            } else if r.recurrence == "weekly" {
                let mut day = self.command.start_date;
                while day <= self.command.end_date {
                    if r.day_of_week.as_deref() == Some(scheduling::weekday(day)) {
                        let (start, end) = scheduling::times(
                            day,
                            r.start_time.as_deref().ok_or(Error::Storage)?,
                            r.end_time.as_deref().ok_or(Error::Storage)?,
                        )?;
                        if r.overlaps(start, end) {
                            record(start, end)
                        }
                    }
                    day = day.succ_opt().ok_or_else(unknown)?;
                }
            }
        }
        Ok(table)
    }
    fn template(&self, week: NaiveDate) -> Result<Occupancy> {
        let mut table = Occupancy::default();
        for r in self.absences.iter().filter(|r| {
            r.is_active
                && r.recurrence == "weekly"
                && r.effective_from
                    .is_some_and(|f| f.date_naive() <= self.command.end_date)
                && r.effective_until
                    .is_some_and(|f| f.date_naive() >= self.command.start_date)
        }) {
            for i in 0..7 {
                let day = week + Duration::days(i);
                if r.day_of_week.as_deref() != Some(scheduling::weekday(day)) {
                    continue;
                }
                let (start, end) = scheduling::times(
                    day,
                    r.start_time.as_deref().ok_or(Error::Storage)?,
                    r.end_time.as_deref().ok_or(Error::Storage)?,
                )?;
                table.block(Busy {
                    group: None,
                    teachers: vec![r.teacher_id.clone()],
                    start,
                    end,
                });
            }
        }
        Ok(table)
    }
}
fn rank(cell: &Cell, attempt: u32) -> u32 {
    if attempt == 0 {
        return 0;
    }
    format!("{}:{}", cell.date, cell.period_definition_id)
        .chars()
        .fold(attempt, |hash, c| {
            (hash ^ (c as u32)).wrapping_mul(16777619)
        })
}
fn candidates<'a>(
    cells: &'a [Cell],
    d: &Demand,
    table: &Occupancy,
    settings: &Settings,
    attempt: u32,
) -> Vec<&'a [Cell]> {
    let mut blocks = vec![];
    for i in 0..cells.len() {
        for span in d.min..=d.max.min(cells.len() - i) {
            let block = &cells[i..i + span];
            if block[0].date != block[span - 1].date
                || block[span - 1].weekly_index != block[0].weekly_index + span - 1
            {
                break;
            }
            if table.compatible(d, block, settings.gap) {
                blocks.push(block)
            }
        }
    }
    blocks.sort_by_cached_key(|v| {
        (
            !settings.preferred.contains(&v[0].period_definition_id),
            rank(&v[0], attempt),
            v[0].starts_at,
            std::cmp::Reverse(v.len()),
            v[0].period_definition_id.clone(),
        )
    });
    blocks
}
fn compatible(left: &[Cell], right: &[Cell], gap: u32) -> bool {
    (left[0].date - right[0].date).num_days().abs() >= gap as i64
        && !left.iter().any(|a| {
            right
                .iter()
                .any(|b| a.starts_at < b.ends_at && b.starts_at < a.ends_at)
        })
}
/// Evaluate a block by how many of the remaining periods would still fit.
fn choose<'a>(blocks: &[&'a [Cell]], remaining: usize, settings: &Settings) -> Option<&'a [Cell]> {
    let mut best = None;
    let mut highest = (0, 0, false);
    for &first in blocks.iter().filter(|b| b.len() <= remaining) {
        let mut selected = vec![first];
        let mut left = remaining - first.len();
        while left > 0 {
            let mut next = None;
            let mut longest = 0;
            for &candidate in blocks {
                if candidate.len() > left || candidate.len() <= longest {
                    continue;
                }
                if selected
                    .iter()
                    .all(|v| compatible(v, candidate, settings.gap))
                {
                    next = Some(candidate);
                    longest = candidate.len();
                    if longest == left {
                        break;
                    }
                }
            }
            let Some(block) = next else { break };
            selected.push(block);
            left -= longest;
        }
        let score = (
            remaining - left,
            first.len(),
            settings.preferred.contains(&first[0].period_definition_id),
        );
        if score > highest {
            highest = score;
            best = Some(first)
        }
    }
    best
}
impl Demand {
    fn place(&self, cells: &[Cell], table: &mut Occupancy) -> Placement {
        let placement = Placement {
            class_subject_id: self.id.clone(),
            display_label: self.label.clone(),
            teacher_ids: self.teachers.clone(),
            cell: cells[0].clone(),
            span: cells.len(),
            cells: cells.to_vec(),
        };
        table.add(&self.group, &placement);
        placement
    }
    fn unmet(&self, week: NaiveDate, table: &Occupancy) -> Option<Unmet> {
        let placed = table.placed(self, week);
        (placed < self.count).then(|| Unmet {
            class_subject_id: self.id.clone(),
            week_key: week,
            required: self.count,
            placed,
        })
    }
}
fn solve(
    demands: &[&Demand],
    cells: &[Cell],
    table: &mut Occupancy,
    settings: &Settings,
    attempt: Option<u32>,
) -> Vec<Placement> {
    if cells.is_empty() {
        return vec![];
    }
    let week = cells[0].week_key;
    let mut subjects = demands.to_vec();
    let options =
        |d: &Demand, t: &Occupancy| candidates(cells, d, t, settings, attempt.unwrap_or_default());
    subjects.sort_by_cached_key(|d| {
        (
            options(d, table).len(),
            std::cmp::Reverse(d.count),
            d.id.as_str().to_string(),
        )
    });
    let mut out = vec![];
    while !subjects.is_empty() {
        if attempt.is_some() {
            let capacity = |d: &Demand| {
                let n = options(d, table)
                    .into_iter()
                    .flatten()
                    .map(|v| v.starts_at)
                    .collect::<HashSet<_>>()
                    .len();
                n as f64 / d.count.saturating_sub(table.placed(d, week)).max(1) as f64
            };
            subjects.sort_by(|a, b| {
                capacity(a)
                    .total_cmp(&capacity(b))
                    .then_with(|| b.count.cmp(&a.count))
                    .then_with(|| a.id.as_str().cmp(b.id.as_str()))
            });
        }
        let d = subjects.remove(0);
        let mut remaining = d.count.saturating_sub(table.placed(d, week));
        let mut blocks = options(d, table);
        while let Some(block) = choose(&blocks, remaining, settings) {
            out.push(d.place(block, table));
            remaining -= block.len();
            if remaining == 0 {
                break;
            }
            blocks.retain(|v| compatible(v, block, settings.gap))
        }
    }
    out
}
struct ClassPlan {
    id: ClassId,
    demands: Vec<Demand>,
    weeks: BTreeMap<NaiveDate, Vec<Cell>>,
    working: HashSet<NaiveDate>,
    placements: Vec<Placement>,
    unmet: Vec<Unmet>,
}
impl ClassPlan {
    fn spread(&mut self, template: &[Placement], occupied: &mut Occupancy, gap: u32) {
        for p in template {
            let Some(d) = self.demands.iter().find(|d| d.id == p.class_subject_id) else {
                continue;
            };
            for (&week, available) in &self.weeks {
                if occupied.placed(d, week) + p.span > d.count {
                    continue;
                }
                let cells: Vec<_> = p
                    .cells
                    .iter()
                    .filter_map(|t| {
                        let mut found = available
                            .iter()
                            .find(|v| v.period_definition_id == t.period_definition_id)?
                            .clone();
                        found.weekly_index = t.weekly_index;
                        Some(found)
                    })
                    .collect();
                if cells.len() == p.span && occupied.compatible(d, &cells, gap) {
                    self.placements.push(d.place(&cells, occupied))
                }
            }
        }
    }
    fn record_shortfalls(&mut self, table: &Occupancy, weekly: bool) {
        self.unmet.clear();
        for subject in &self.demands {
            for &week in self.weeks.keys() {
                if (!weekly || self.working.contains(&week))
                    && let Some(missing) = subject.unmet(week, table)
                {
                    self.unmet.push(missing)
                }
            }
        }
        if !weekly {
            self.unmet.sort_by_key(|u| u.week_key)
        }
    }
    fn fill(&mut self, settings: &Settings, table: &mut Occupancy) {
        let subjects: Vec<_> = self.demands.iter().collect();
        for cells in self.weeks.values() {
            self.placements
                .extend(solve(&subjects, cells, table, settings, None))
        }
        self.record_shortfalls(table, settings.weekly)
    }
    fn finish(
        self,
        school: &SchoolId,
        at: Instant,
        mut next: impl FnMut() -> String,
    ) -> Result<Planned> {
        let mut sessions = vec![];
        for p in &self.placements {
            let id = LessonId::new(&next())?;
            sessions.push(LessonSession {
                id,
                school_id: school.clone(),
                class_group_id: self.id.clone(),
                class_subject_id: p.class_subject_id.clone(),
                schedule_id: None,
                timetable_generated: true,
                timetable_teacher_ids: p.teacher_ids.clone(),
                status: Status::Pending,
                is_exception: false,
                starts_at: p.cell.starts_at,
                ends_at: p.cells.last().ok_or(Error::Storage)?.ends_at,
                display_label: p.display_label.clone(),
                session_note: None,
                created_at: at,
            });
        }
        Ok(Planned {
            class_group_id: self.id,
            sessions,
            placements: self.placements,
            unmet_workloads: self.unmet,
        })
    }
}
fn missing(items: &[Unmet], week: NaiveDate) -> usize {
    items
        .iter()
        .filter(|v| v.week_key == week)
        .map(|v| v.required - v.placed)
        .sum()
}
impl Input {
    fn prepare(
        &self,
        c: &Class,
        mut cells: Vec<Cell>,
        index: &HashMap<String, usize>,
    ) -> Result<ClassPlan> {
        let mut weeks = BTreeMap::new();
        let mut working = HashSet::new();
        if self.settings.weekly {
            let mut day = self.command.start_date;
            while day <= self.command.end_date {
                let week = monday(day);
                weeks.entry(week).or_insert_with(Vec::new);
                if day.weekday().num_days_from_monday() < 5
                    && !scheduling::blocked(&self.grid.events, c, day)
                {
                    working.insert(week);
                }
                day = day.succ_opt().ok_or_else(unknown)?;
            }
        }
        for v in &mut cells {
            if self.settings.weekly {
                v.weekly_index = *index.get(&v.period_definition_id).ok_or(Error::Storage)?
            }
        }
        for cell in cells {
            weeks.entry(cell.week_key).or_default().push(cell)
        }
        Ok(ClassPlan {
            id: c.id.clone(),
            demands: self.demands(c)?,
            weeks,
            working,
            placements: vec![],
            unmet: vec![],
        })
    }
    fn repair(&self, plans: &mut [ClassPlan], fixed: &Occupancy, all: bool) -> Result<()> {
        let mut weeks: Vec<_> = plans
            .iter()
            .flat_map(|plan| plan.unmet.iter().map(|m| m.week_key))
            .collect();
        weeks.sort();
        weeks.dedup();
        for week in weeks {
            let previous: usize = plans.iter().map(|v| missing(&v.unmet, week)).sum();
            if previous == 0 {
                continue;
            }
            let mut base = fixed.clone();
            for plan in plans.iter() {
                for p in plan.placements.iter().filter(|p| p.cell.week_key != week) {
                    base.add(&plan.id, p)
                }
            }
            let cells = if all {
                let dates = Dates {
                    start_date: week.max(self.command.start_date),
                    end_date: (week + Duration::days(6)).min(self.command.end_date),
                };
                for c in &self.groups {
                    for day in dates
                        .start_date
                        .iter_days()
                        .take_while(|v| *v <= dates.end_date)
                    {
                        if scheduling::blocked(&self.grid.events, c, day) {
                            let (start, end) = Dates {
                                start_date: day,
                                end_date: day,
                            }
                            .utc()?;
                            base.block(Busy {
                                group: Some(c.id.clone()),
                                teachers: vec![],
                                start,
                                end,
                            });
                        }
                    }
                }
                self.grid.cells(None, dates)?
            } else {
                plans[0].weeks.get(&week).cloned().unwrap_or_default()
            };
            if cells.is_empty() {
                continue;
            }
            let demands: Vec<_> = plans
                .iter()
                .filter(|p| !all || p.weeks.get(&week).is_some_and(|cells| !cells.is_empty()))
                .flat_map(|p| &p.demands)
                .collect();
            let mut fewest = previous;
            let mut best = None;
            for attempt in 0..=if all { 16 } else { 0 } {
                let mut table = base.clone();
                let rows = solve(
                    &demands,
                    &cells,
                    &mut table,
                    &self.settings,
                    all.then_some(attempt),
                );
                let missed = demands
                    .iter()
                    .map(|d| d.count.saturating_sub(table.placed(d, week)))
                    .sum::<usize>();
                if missed < fewest {
                    fewest = missed;
                    best = Some((rows, table));
                    if missed == 0 {
                        break;
                    }
                }
            }
            if let Some((placements, table)) = best {
                for plan in plans.iter_mut() {
                    plan.placements.retain(|p| p.cell.week_key != week);
                    plan.placements.extend(
                        placements
                            .iter()
                            .filter(|p| plan.demands.iter().any(|d| d.id == p.class_subject_id))
                            .cloned(),
                    );
                    plan.record_shortfalls(&table, true);
                }
            }
        }
        Ok(())
    }
    pub fn plan(&self, at: Instant, mut next: impl FnMut() -> String) -> Result<Timetable> {
        let mut result = Timetable {
            academic_year_id: self.command.academic_year_id.clone(),
            class_groups: vec![],
            skipped_class_group_ids: vec![],
        };
        if self.groups.is_empty() {
            return Ok(result);
        }
        let dates = self.command.dates();
        let grids = self
            .groups
            .iter()
            .map(|g| self.grid.cells(Some(g), dates))
            .collect::<Result<Vec<_>>>()?;
        if grids.iter().all(Vec::is_empty) {
            return Err(Error::Conflict("TIMETABLE_NO_TEACHING_SLOTS","No teaching slots in the selected date range. Check the academic year’s period grid and school calendar.".into()));
        }
        let start = NaiveDate::from_ymd_opt(2026, 1, 5).ok_or(Error::Storage)?;
        let reference = self.grid.cells(
            None,
            Dates {
                start_date: start,
                end_date: start + Duration::days(6),
            },
        )?;
        let index = reference
            .iter()
            .map(|v| (v.period_definition_id.clone(), v.weekly_index))
            .collect();
        let mut template = self.template(start)?;
        let fixed = self.fixed()?;
        let mut occupied = fixed.clone();
        let mut plans = vec![];
        for (group, cells) in self.groups.iter().zip(grids) {
            let mut plan = self.prepare(group, cells, &index)?;
            let before = occupied.clone();
            if self.settings.weekly {
                let subjects: Vec<_> = plan.demands.iter().collect();
                let pattern = solve(&subjects, &reference, &mut template, &self.settings, None);
                plan.spread(&pattern, &mut occupied, self.settings.gap)
            }
            plan.fill(&self.settings, &mut occupied);
            if self.settings.weekly && !plan.unmet.is_empty() {
                self.repair(std::slice::from_mut(&mut plan), &before, false)?;
                occupied = before;
                for p in &plan.placements {
                    occupied.add(&plan.id, p)
                }
            }
            plans.push(plan);
        }
        if self.settings.weekly && self.command.class_group_id.is_none() {
            self.repair(&mut plans, &fixed, true)?
        }
        let mut committed = fixed;
        for (group, plan) in self.groups.iter().zip(plans) {
            if self.settings.strict
                && let Some(m) = plan.unmet.first()
            {
                return Err(Error::Conflict(
                    "TIMETABLE_WORKLOAD_UNSATISFIED",
                    format!(
                        "Could not place {}/{} periods for class subject {} in week {}",
                        m.placed, m.required, m.class_subject_id, m.week_key
                    ),
                ));
            }
            for p in &plan.placements {
                let d = plan
                    .demands
                    .iter()
                    .find(|d| d.id == p.class_subject_id)
                    .ok_or(Error::Storage)?;
                if !committed.available(
                    d,
                    p.cell.starts_at,
                    p.cells.last().ok_or(Error::Storage)?.ends_at,
                ) {
                    return Err(Error::Conflict(
                        "SCHEDULE_CONFLICT",
                        "Generated session conflicts with the current timetable".into(),
                    ));
                }
                committed.add(&group.id, p);
            }
            result
                .class_groups
                .push(plan.finish(&group.school_id, at, &mut next)?);
        }
        Ok(result)
    }
}
