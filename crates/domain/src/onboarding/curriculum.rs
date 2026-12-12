use super::*;
use crate::teaching::{ClassSubject, Subject, Workload};

macro_rules! spec {
 ($name:ident { $($field:ident:$ty:ty),* $(,)? }) => {
    #[derive(Deserialize,Serialize,Clone)]
    #[serde(rename_all="camelCase",deny_unknown_fields)]
    pub struct $name { $(pub $field:$ty,)* }
 };
}
spec!(Selection{templates:Vec<String>,levels:Vec<LevelChoice>});
spec!(LevelChoice{grade_level_id:String,class_count:u32,capacity:u32,class_naming_mode:Option<String>});
spec!(Dataset{id:String,version:String,schema_version:u8,country_code:String,disciplines:Vec<Entry>,subject_categories:Vec<Entry>,grade_scales:Vec<Scale>,calendar_profiles:Vec<Calendar>,templates:Vec<Template>});
spec!(Entry {
    code: String,
    name: String
});
spec!(Calendar{code:String,period_type:String,periods:Vec<Term>});
spec!(Term {
    code: String,
    name: String,
    weight: f64
});
spec!(Template{id:String,label:String,description:String,cycle:String,calendar_profile_code:String,report_presentation:Presentation,grade_levels:Vec<Level>});
spec!(Presentation {
    include_summary: bool,
    include_comments: bool
});
spec!(Level{id:String,code:String,name:String,short_label:String,order:u32,exam_year:Option<bool>,exam_name:Option<String>,subjects:Vec<Course>,report_modules:Vec<Module>,grading_policy:Policy});
spec!(Policy {
    grade_scale_code: String,
    pass_threshold: f64
});
spec!(Course{code:String,name:String,short_name:String,discipline_code:String,category_code:String,coefficient:f64,is_optional:bool,chapters:Vec<Chapter>,report_module_code:Option<String>,report_order:u32});
spec!(Chapter {
    code: String,
    title: String,
    order: u32
});
spec!(Module{code:String,name:String,order:u32,weighting_mode:String,explicit_weight:Option<f64>});
spec!(Scale{code:String,name:String,min_score:f64,max_score:f64,decimal_places:u8,rounding_mode:String,interval_convention:String,ranges:Vec<Range>});
spec!(Range {
    code: String,
    min_score: f64,
    max_score: f64,
    label: String
});
spec!(Counts {
    grade_level_count: usize,
    class_group_count: usize,
    subject_count: usize,
    class_subject_count: usize,
    grade_scale_count: usize,
    report_module_count: usize,
    report_subject_assignment_count: usize
});

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: String,
    pub school_id: SchoolId,
    pub short_name: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ReportModule {
    pub id: String,
    pub school_id: SchoolId,
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
    pub name: String,
    pub short_name: String,
    pub order: u32,
    pub weighting_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_weight: Option<f64>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}
use crate::logbook::{ChapterLink, Matter};
#[derive(Default)]
pub struct Structure {
    pub disciplines: Vec<CatalogItem>,
    pub categories: Vec<CatalogItem>,
    pub grades: Vec<Grade>,
    pub classes: Vec<Class>,
    pub subjects: Vec<Subject>,
    pub offerings: Vec<ClassSubject>,
    pub scales: Vec<GradeScale>,
    pub modules: Vec<ReportModule>,
    pub matters: Vec<Matter>,
    pub progress: Vec<ChapterLink>,
}
impl Structure {
    pub fn counts(&self) -> Counts {
        Counts {
            grade_level_count: self.grades.len(),
            class_group_count: self.classes.len(),
            subject_count: self.subjects.len(),
            class_subject_count: self.offerings.len(),
            grade_scale_count: self.scales.len(),
            report_module_count: self.modules.len(),
            report_subject_assignment_count: self
                .subjects
                .iter()
                .filter(|s| s.report_module_id.is_some())
                .count(),
        }
    }
}
type Chosen<'a> = (&'a Template, &'a Level, &'a LevelChoice);
fn distinct<T: std::hash::Hash + Eq>(mut keys: impl Iterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    keys.all(|k| seen.insert(k))
}
fn invalid() -> Error {
    Error::Invalid("Invalid onboarding dataset")
}
impl Dataset {
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != 1
            || !matches!(self.country_code.as_str(), "CI" | "FR")
            || self.version.split('.').count() != 3
            || self.version.split('.').any(|n| n.parse::<u32>().is_err())
            || self.templates.is_empty()
            || self.calendar_profiles.is_empty()
            || self.disciplines.is_empty()
            || self.subject_categories.is_empty()
            || self.grade_scales.is_empty()
            || !distinct(self.templates.iter().map(|r| r.id.to_uppercase()))
            || !distinct(self.disciplines.iter().map(|r| r.code.to_uppercase()))
            || !distinct(
                self.subject_categories
                    .iter()
                    .map(|r| r.code.to_uppercase()),
            )
            || !distinct(self.grade_scales.iter().map(|r| r.code.to_uppercase()))
            || !distinct(self.calendar_profiles.iter().map(|r| r.code.to_uppercase()))
        {
            return Err(invalid());
        }
        for s in &self.grade_scales {
            if s.min_score != 0.
                || s.max_score <= 0.
                || s.decimal_places > 3
                || !matches!(s.rounding_mode.as_str(), "nearest" | "truncate")
                || s.interval_convention != "continuous"
                || s.ranges.first().is_none_or(|r| r.min_score != 0.)
                || s.ranges.last().is_none_or(|r| r.max_score != s.max_score)
                || s.ranges
                    .windows(2)
                    .any(|r| r[0].max_score != r[1].min_score)
                || s.ranges.iter().any(|r| r.min_score >= r.max_score)
            {
                return Err(invalid());
            }
        }
        for c in &self.calendar_profiles {
            if !matches!(c.period_type.as_str(), "semester" | "trimester")
                || c.periods.is_empty()
                || !distinct(c.periods.iter().map(|r| r.code.to_uppercase()))
                || c.periods.iter().any(|t| t.weight <= 0.)
            {
                return Err(invalid());
            }
        }
        for t in &self.templates {
            if t.grade_levels.is_empty()
                || !self
                    .calendar_profiles
                    .iter()
                    .any(|c| c.code == t.calendar_profile_code)
                || !distinct(t.grade_levels.iter().map(|r| r.order))
                || !distinct(t.grade_levels.iter().map(|r| r.code.to_uppercase()))
            {
                return Err(invalid());
            }
            for l in &t.grade_levels {
                let p = &l.grading_policy;
                if l.order == 0
                    || l.id != format!("{}:{}", t.id, l.code)
                    || !self.grade_scales.iter().any(|s| {
                        s.code == p.grade_scale_code
                            && p.pass_threshold >= 0.
                            && p.pass_threshold <= s.max_score
                    })
                    || l.subjects.is_empty()
                    || !distinct(l.subjects.iter().map(|v| v.code.to_uppercase()))
                    || !distinct(
                        l.subjects
                            .iter()
                            .map(|v| (&v.report_module_code, v.report_order)),
                    )
                    || !distinct(l.report_modules.iter().map(|v| v.code.to_uppercase()))
                    || !distinct(l.report_modules.iter().map(|v| v.order))
                {
                    return Err(invalid());
                }
                for m in &l.report_modules {
                    if m.order == 0
                        || !matches!(
                            m.weighting_mode.as_str(),
                            "explicit" | "subject_coefficients"
                        )
                        || (m.weighting_mode == "explicit") != m.explicit_weight.is_some()
                        || m.explicit_weight.is_some_and(|w| w <= 0.)
                    {
                        return Err(invalid());
                    }
                }
                for s in &l.subjects {
                    if s.coefficient <= 0.
                        || s.name.trim().is_empty()
                        || !self.disciplines.iter().any(|r| r.code == s.discipline_code)
                        || !self
                            .subject_categories
                            .iter()
                            .any(|r| r.code == s.category_code)
                        || s.report_module_code
                            .as_ref()
                            .is_some_and(|k| !l.report_modules.iter().any(|m| &m.code == k))
                        || !distinct(s.chapters.iter().map(|v| v.code.to_uppercase()))
                        || !distinct(s.chapters.iter().map(|v| v.order))
                        || s.chapters
                            .iter()
                            .any(|c| c.order == 0 || c.title.trim().is_empty())
                    {
                        return Err(invalid());
                    }
                }
            }
        }
        Ok(())
    }
    pub fn resolve<'a>(&'a self, q: &'a Selection) -> Result<Vec<Chosen<'a>>> {
        if q.templates.is_empty() || !distinct(q.templates.iter()) {
            return Err(conflict("STRUCTURE_TEMPLATE_REQUIRED"));
        }
        let templates = q
            .templates
            .iter()
            .map(|k| {
                self.templates
                    .iter()
                    .find(|t| &t.id == k)
                    .ok_or_else(|| conflict("UNKNOWN_STRUCTURE_TEMPLATE"))
            })
            .collect::<Result<Vec<_>>>()?;
        self.compatible_calendars(&templates)?;
        if q.levels.is_empty() || !distinct(q.levels.iter().map(|v| &v.grade_level_id)) {
            return Err(conflict("STRUCTURE_LEVEL_REQUIRED"));
        }
        let mut rows = Vec::new();
        let mut size = 0u64;
        for choice in &q.levels {
            let (t, l) = templates
                .iter()
                .find_map(|t| {
                    t.grade_levels
                        .iter()
                        .find(|l| l.id == choice.grade_level_id)
                        .map(|l| (*t, l))
                })
                .ok_or_else(|| conflict("STRUCTURE_LEVEL_NOT_ALLOWED"))?;
            if choice.class_count == 0
                || choice.capacity == 0
                || !matches!(
                    choice.class_naming_mode.as_deref(),
                    None | Some("alphabetical" | "numerical")
                )
            {
                return Err(Error::Invalid("Invalid class selection"));
            }
            size += u64::from(choice.class_count)
                * (1 + l
                    .subjects
                    .iter()
                    .map(|s| 1 + s.chapters.len() as u64)
                    .sum::<u64>());
            if size > 100_000 {
                return Err(Error::Invalid("Structure exceeds transaction capacity"));
            }
            rows.push((t, l, choice));
        }
        Ok(rows)
    }
    fn compatible_calendars(&self, templates: &[&Template]) -> Result<&Calendar> {
        let mut profiles = templates.iter().map(|t| {
            self.calendar_profiles
                .iter()
                .find(|profile| profile.code == t.calendar_profile_code)
                .ok_or_else(invalid)
        });
        let first = profiles.next().ok_or_else(invalid)??;
        for c in profiles {
            let c = c?;
            if c.period_type != first.period_type
                || c.periods.len() != first.periods.len()
                || c.periods
                    .iter()
                    .zip(&first.periods)
                    .any(|(a, b)| a.code != b.code || a.name != b.name || a.weight != b.weight)
            {
                return Err(conflict("STRUCTURE_CALENDAR_CONFLICT"));
            }
        }
        Ok(first)
    }
    pub fn fallback_periods(
        &self,
        q: &Selection,
        year: &AcademicYear,
        now: Instant,
        id: impl Fn() -> String,
    ) -> Result<Vec<Period>> {
        let templates = self
            .resolve(q)?
            .into_iter()
            .map(|(t, _, _)| t)
            .collect::<Vec<_>>();
        let c = self.compatible_calendars(&templates)?;
        let n = c.periods.len() as i64;
        let days = (year.end_date - year.start_date).num_days() + 1;
        if days < n {
            return Err(conflict("STRUCTURE_CALENDAR_INVALID"));
        }
        c.periods
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let i = i as i64;
                let start_date = year.start_date + chrono::Duration::days(days * i / n);
                let end_date = if i + 1 == n {
                    year.end_date
                } else {
                    year.start_date + chrono::Duration::days(days * (i + 1) / n - 1)
                };
                Ok(Period {
                    id: id(),
                    school_id: year.school_id.clone(),
                    academic_year_id: year.id.clone(),
                    name: p.name.clone(),
                    short_name: Some(academic::short_name(&p.name, None)?),
                    period_type: Some(c.period_type.clone()),
                    start_date,
                    end_date,
                    is_published: false,
                    created_at: now,
                })
            })
            .collect()
    }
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
