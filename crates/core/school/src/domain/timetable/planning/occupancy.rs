use super::*;

#[derive(Clone)]
pub(super) struct Busy {
    pub(super) group: Option<ClassId>,
    pub(super) teachers: Vec<ActorId>,
    pub(super) start: Instant,
    pub(super) end: Instant,
}
#[derive(Default, Clone)]
pub(super) struct Occupancy {
    intervals: HashMap<NaiveDate, Vec<Busy>>,
    counts: HashMap<(OfferingId, NaiveDate), usize>,
    dates: HashMap<OfferingId, Vec<NaiveDate>>,
}
impl Occupancy {
    pub(super) fn block(&mut self, v: Busy) {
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
    pub(super) fn available(&self, d: &Demand, start: Instant, end: Instant) -> bool {
        self.intervals.get(&start.date_naive()).is_none_or(|rows| {
            !rows.iter().any(|r| {
                r.start < end
                    && start < r.end
                    && (r.group.as_ref() == Some(&d.group)
                        || d.teachers.iter().any(|id| r.teachers.contains(id)))
            })
        })
    }
    pub(super) fn compatible(&self, d: &Demand, cells: &[Cell], gap: u32) -> bool {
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
    pub(super) fn placed(&self, d: &Demand, week: NaiveDate) -> usize {
        self.counts
            .get(&(d.id.clone(), week))
            .copied()
            .unwrap_or_default()
    }
    pub(super) fn add(&mut self, group: &ClassId, p: &Placement) {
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
    pub(super) fn fixed(&self) -> Result<Occupancy> {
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
    pub(super) fn template(&self, week: NaiveDate) -> Result<Occupancy> {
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
