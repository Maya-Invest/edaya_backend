use super::*;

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
    /// Present on a proposal. Send it back to write exactly these lessons.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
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
            revision: None,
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
