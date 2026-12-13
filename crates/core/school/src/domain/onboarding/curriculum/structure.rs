use super::*;

impl Dataset {
    pub fn build(
        &self,
        q: &Selection,
        year: &AcademicYear,
        now: Instant,
        id: impl Fn() -> String,
    ) -> Result<Structure> {
        let school = &year.school_id;
        let mut out = Structure::default();
        let mut scales = HashMap::new();
        let catalog = |entries: &[Entry], target: &mut Vec<CatalogItem>, active: bool| {
            entries
                .iter()
                .map(|e| {
                    let key = id();
                    target.push(CatalogItem {
                        id: key.clone(),
                        school_id: school.clone(),
                        name: e.name.clone(),
                        short_name: e.name.clone(),
                        is_active: active.then_some(true),
                        created_at: now,
                        updated_at: active.then_some(now),
                    });
                    (e.code.clone(), key)
                })
                .collect::<HashMap<_, _>>()
        };
        let disciplines = catalog(&self.disciplines, &mut out.disciplines, true);
        let categories = catalog(&self.subject_categories, &mut out.categories, false);
        for (t, l, choice) in self.resolve(q)? {
            let gid = GradeId::new(&id())?;
            let policy = &l.grading_policy;
            let scale = self
                .grade_scales
                .iter()
                .find(|s| s.code == policy.grade_scale_code)
                .ok_or_else(invalid)?;
            let idx = *scales.entry(&scale.code).or_insert_with(|| {
                let idx = out.scales.len();
                out.scales.push(GradeScale {
                    id: id(),
                    school_id: school.clone(),
                    name: scale.name.clone(),
                    short_name: Some(scale.name.clone()),
                    min_score: scale.min_score,
                    max_score: scale.max_score,
                    decimal_places: Some(scale.decimal_places),
                    rounding_mode: Some(scale.rounding_mode.clone()),
                    interval_convention: Some(scale.interval_convention.clone()),
                    revision: Some(0),
                    description: None,
                    is_default: Some(idx == 0),
                    created_at: Some(now),
                    ranges: scale
                        .ranges
                        .iter()
                        .map(|r| ScoreRange {
                            id: Some(id()),
                            letter: r.code.clone(),
                            min_score: r.min_score,
                            max_score: r.max_score,
                            interpretation: Some(r.label.clone()),
                        })
                        .collect(),
                });
                idx
            });
            out.grades.push(Grade {
                id: gid.clone(),
                school_id: school.clone(),
                name: l.name.clone(),
                short_name: Some(l.short_label.clone()),
                order: l.order,
                cycle: Some(t.cycle.clone()),
                created_at: now,
                report_settings: vec![ReportSetting {
                    academic_year_id: year.id.clone(),
                    revision: 1,
                    pass_threshold: Some(policy.pass_threshold),
                }],
                grading_policies: vec![GradingPolicy {
                    academic_year_id: year.id.clone(),
                    revision: 1,
                    scale: out.scales[idx].clone(),
                    status: Some("completed".into()),
                    work_id: None,
                    failure_code: None,
                    cursor: None,
                }],
            });
            let mut modules = HashMap::new();
            for m in &l.report_modules {
                let key = id();
                modules.insert(m.code.clone(), key.clone());
                out.modules.push(ReportModule {
                    id: key,
                    school_id: school.clone(),
                    academic_year_id: year.id.clone(),
                    grade_level_id: gid.clone(),
                    name: m.name.clone(),
                    short_name: m.name.clone(),
                    order: m.order,
                    weighting_mode: m.weighting_mode.clone(),
                    explicit_weight: m.explicit_weight,
                    created_at: now,
                });
            }
            let mut subjects = Vec::new();
            for s in &l.subjects {
                let key = AcademicSubjectId::new(&id())?;
                let color = match s.category_code.as_str() {
                    "LANGUAGES" => "sky",
                    "HUMANITIES" | "ARTS" => "warm",
                    _ => "mint",
                };
                let workload = Workload {
                    coefficient: Some(s.coefficient),
                    periods_per_week: None,
                    min_period_span: None,
                    max_period_span: None,
                };
                out.subjects.push(Subject {
                    id: key.clone(),
                    school_id: school.clone(),
                    grade_level_id: gid.clone(),
                    academic_year_id: year.id.clone(),
                    name: s.name.clone(),
                    short_name: Some(s.short_name.clone()),
                    category_id: categories
                        .get(&s.category_code)
                        .ok_or_else(invalid)?
                        .clone(),
                    discipline_id: Some(
                        disciplines
                            .get(&s.discipline_code)
                            .ok_or_else(invalid)?
                            .clone(),
                    ),
                    report_module_id: s
                        .report_module_code
                        .as_ref()
                        .and_then(|k| modules.get(k))
                        .cloned(),
                    report_order: s.report_order,
                    is_optional: s.is_optional,
                    color: color.into(),
                    workload: workload.clone(),
                    created_at: now,
                });
                let start = out.matters.len();
                for c in &s.chapters {
                    out.matters.push(Matter {
                        id: id(),
                        subject_id: key.clone(),
                        name: c.title.clone(),
                        short_name: academic::short_name(&c.title, None)?,
                        description: Some(c.title.clone()),
                        sequence_order: c.order.into(),
                        progress_weight: 1.,
                        estimated_hours: Some(2.),
                        created_at: now,
                    });
                }
                out.matters[start..].sort_by(|a, b| a.sequence_order.total_cmp(&b.sequence_order));
                subjects.push((key, workload, !s.is_optional, start..out.matters.len()));
            }
            for i in 0..choice.class_count {
                let suffix =
                    if i < 10 && choice.class_naming_mode.as_deref() == Some("alphabetical") {
                        char::from(b'A' + i as u8).to_string()
                    } else {
                        (i + 1).to_string()
                    };
                let name = format!("{} {suffix}", l.short_label);
                let class = ClassId::new(&id())?;
                out.classes.push(Class {
                    id: class.clone(),
                    name: name.clone(),
                    short_name: Some(name),
                    created_at: Some(now),
                    school_id: school.clone(),
                    academic_year_id: year.id.clone(),
                    grade_level_id: gid.clone(),
                    homeroom_staff_id: None,
                    grade_order: l.order as i32,
                    capacity: Some(choice.capacity),
                    attendance_mode: AttendanceMode::Session,
                });
                for (subject, load, offered, range) in &subjects {
                    let key = OfferingId::new(&id())?;
                    out.offerings.push(ClassSubject {
                        id: key.clone(),
                        class_group_id: class.clone(),
                        subject_id: subject.clone(),
                        workload: load.clone(),
                        created_at: now,
                        is_offered: *offered,
                        participation_revision: 0,
                        chapter_count: range.len() as u32,
                        completed_percentage: 0.,
                        ongoing_chapter_count: 0,
                        completed_chapter_count: 0,
                    });
                    for m in &out.matters[range.clone()] {
                        out.progress.push(ChapterLink {
                            started_at: None,
                            completed_at: None,
                            id: id(),
                            class_subject_id: key.clone(),
                            subject_matter_id: m.id.clone(),
                            status: "not_started".into(),
                            completed_percentage: 0.,
                            updated_at: now,
                        });
                    }
                }
            }
        }
        Ok(out)
    }
}
