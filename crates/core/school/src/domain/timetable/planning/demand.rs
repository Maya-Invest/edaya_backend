use super::*;

pub(super) struct Demand {
    pub(super) id: OfferingId,
    pub(super) group: ClassId,
    pub(super) teachers: Vec<ActorId>,
    pub(super) label: String,
    pub(super) count: usize,
    pub(super) min: usize,
    pub(super) max: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Input {
    pub grid: Grid,
    pub settings: Settings,
    pub command: Generate,
    pub groups: Vec<Class>,
    pub program: Program,
    pub assignments: Vec<Assignment>,
    pub active_teachers: Vec<ActorId>,
    pub absences: Vec<Absence>,
    pub lessons: Vec<LessonSession>,
    pub assessments: Vec<assessments::Sheet>,
}
impl Input {
    pub(super) fn demands(&self, c: &Class) -> Result<Vec<Demand>> {
        let (start, end) = self.command.dates().utc()?;
        let p = &self.command.placement_parameters;
        let mut rows = vec![];
        for o in self
            .program
            .offerings
            .iter()
            .filter(|v| v.class_group_id == c.id && v.is_offered)
        {
            // The school leaves this subject out of this run.
            if p.periods_per_week_by_class_subject_id.get(o.id.as_str()) == Some(&0) {
                continue;
            }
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
                        && self.active_teachers.contains(&a.teacher_id)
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
