use super::*;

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
    pub(super) fn compatible_calendars(&self, templates: &[&Template]) -> Result<&Calendar> {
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
}
