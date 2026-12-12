use super::*;
use assessments::{conflict, required};
use catalog::{Grade, GradeScale, GradingPolicy, ProgressCursor, ReportSetting, ScoreRange};
use onboarding::curriculum::ReportModule;
use std::collections::HashSet;

fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum ScaleAction {
    Metadata,
    Interval,
    RemoveInterval,
    Convert,
    Delete,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ModuleAction {
    Save,
    Delete,
    Reorder,
    Assign,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub min_score: f64,
    pub max_score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal_places: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounding_mode: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub description: Option<Option<String>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Interval {
    pub id: String,
    pub letter: String,
    pub min_score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpretation: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScaleEdit {
    pub request_id: String,
    pub id: String,
    pub expected_revision: u32,
    pub action: ScaleAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<Interval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_id: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScopeKey {
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PolicyEdit {
    pub request_id: String,
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
    pub expected_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_scale_revision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmed: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ModuleEdit {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub order: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weighting_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_weight: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub subject_id: AcademicSubjectId,
    #[serde(deserialize_with = "Option::deserialize")]
    pub module_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reorder {
    pub module_id: String,
    pub order: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReportEdit {
    pub request_id: String,
    pub grade_level_id: GradeId,
    pub academic_year_id: YearId,
    pub expected_revision: u32,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub pass_threshold: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ModuleAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module: Option<ModuleEdit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub module_id: Option<String>,
    #[serde(default)]
    pub assignments: Vec<Assignment>,
    #[serde(default)]
    pub module_orders: Vec<Reorder>,
}

fn representable(score: f64, precision: u8) -> bool {
    let value = score * 10f64.powi(precision.into());
    value.is_finite() && (value - value.round()).abs() <= 4. * f64::EPSILON * value.abs().max(1.)
}
impl GradeScale {
    pub fn same_rules(&self, other: &Self) -> bool {
        self.id == other.id
            && self.min_score == other.min_score
            && self.max_score == other.max_score
            && self.decimal_places == other.decimal_places
            && self.rounding_mode == other.rounding_mode
            && self.ranges == other.ranges
    }
    fn thresholds(&mut self) -> Result<()> {
        let error =
            Error::Invalid("Intervals must cover the grading scale without gaps or overlaps");
        let precision = self.decimal_places.unwrap_or(1);
        if precision > 3
            || self.min_score < 0.
            || !matches!(self.rounding_mode.as_deref(), Some("nearest" | "truncate"))
        {
            return Err(Error::Invalid("Invalid grading scale"));
        }
        if self.min_score >= self.max_score {
            return Err(conflict(
                "INVALID_SCALE_BOUNDS",
                "Scale minimum must be less than its maximum",
            ));
        }
        if self.interval_convention.as_deref() != Some("continuous") {
            if self
                .ranges
                .iter()
                .any(|r| r.min_score < self.min_score || r.max_score > self.max_score)
            {
                return Err(error);
            }
            return Ok(());
        }
        if !representable(self.min_score, precision) || !representable(self.max_score, precision) {
            return Err(Error::Invalid(
                "Scale precision does not support these bounds",
            ));
        }
        self.ranges
            .sort_by(|a, b| a.min_score.total_cmp(&b.min_score));
        let mut ids = HashSet::new();
        let mut labels = HashSet::new();
        let mut next = self.max_score;
        for r in self.ranges.iter_mut().rev() {
            if r.min_score >= next
                || !ids.insert(required(r.id.as_deref().unwrap_or_default())?)
                || !labels.insert(r.letter.clone())
                || r.interpretation
                    .as_ref()
                    .is_none_or(|s| s.trim().is_empty())
            {
                return Err(error);
            }
            r.max_score = next;
            next = r.min_score;
        }
        if !self.ranges.is_empty() && next != self.min_score {
            return Err(error);
        }
        Ok(())
    }
    pub fn check_threshold(&self, score: f64) -> Result<()> {
        if score < self.min_score
            || score > self.max_score
            || !representable(score, self.decimal_places.unwrap_or(1))
        {
            return Err(conflict(
                "INVALID_REPORT_PASS_THRESHOLD",
                "Passing threshold must match the grading scale bounds and precision",
            ));
        }
        Ok(())
    }
}
impl ScaleEdit {
    pub fn apply(
        &self,
        school: &SchoolId,
        previous: Option<GradeScale>,
        used: bool,
        now: Instant,
        generate: impl Fn() -> String,
    ) -> Result<GradeScale> {
        let revision = previous.as_ref().and_then(|s| s.revision).unwrap_or(0);
        if self.expected_revision != revision {
            return Err(conflict(
                "GRADE_SCALE_REVISION_CONFLICT",
                "Reload the scale before saving",
            ));
        }
        let exists = previous.is_some();
        if !exists && (self.action != ScaleAction::Metadata || self.metadata.is_none()) {
            return Err(conflict("GRADE_SCALE_REQUIRED", "Create the scale first"));
        }
        let mut s = previous.unwrap_or(GradeScale {
            id: required(&self.id)?,
            school_id: school.clone(),
            name: String::new(),
            short_name: None,
            min_score: 0.,
            max_score: 0.,
            decimal_places: Some(1),
            rounding_mode: Some("nearest".into()),
            interval_convention: Some("continuous".into()),
            revision: Some(0),
            description: None,
            is_default: Some(false),
            created_at: Some(now),
            ranges: vec![],
        });
        let protected = used || s.is_default == Some(true);
        if self.action == ScaleAction::Delete {
            if protected {
                return Err(conflict(
                    "GRADE_SCALE_IN_USE",
                    "A default or referenced scale cannot be deleted",
                ));
            }
            return Ok(s);
        }
        if self.action == ScaleAction::Metadata {
            let data = self
                .metadata
                .as_ref()
                .ok_or_else(|| conflict("SCALE_METADATA_REQUIRED", "Scale details are required"))?;
            s.name = required(&data.name)?;
            s.short_name = Some(academic::short_name(
                &s.name,
                data.short_name.as_deref().or(s.short_name.as_deref()),
            )?);
            s.min_score = data.min_score;
            s.max_score = data.max_score;
            s.decimal_places = Some(data.decimal_places.unwrap_or(1));
            s.rounding_mode = Some(
                data.rounding_mode
                    .clone()
                    .unwrap_or_else(|| "nearest".into()),
            );
            if let Some(description) = &data.description {
                s.description = description.as_deref().map(required).transpose()?
            }
        } else if self.action == ScaleAction::Convert {
            s.interval_convention = Some("continuous".into());
            for r in &mut s.ranges {
                r.id.get_or_insert_with(&generate);
                r.interpretation.get_or_insert_with(|| r.letter.clone());
            }
        } else if s.interval_convention.as_deref() != Some("continuous") {
            return Err(conflict(
                "GRADE_SCALE_CONVERSION_REQUIRED",
                "Convert legacy intervals explicitly before editing thresholds",
            ));
        } else if self.action == ScaleAction::Interval {
            let r = self
                .interval
                .as_ref()
                .ok_or_else(|| conflict("INTERVAL_REQUIRED", "An interval is required"))?;
            let id = required(&r.id)?;
            s.ranges.retain(|i| i.id.as_ref() != Some(&id));
            s.ranges.push(ScoreRange {
                id: Some(id),
                letter: required(&r.letter)?,
                min_score: r.min_score,
                max_score: s.max_score,
                interpretation: r.interpretation.as_deref().map(required).transpose()?,
            })
        } else {
            let index = s
                .ranges
                .iter()
                .position(|r| r.id.is_some() && r.id == self.interval_id)
                .ok_or_else(|| conflict("INTERVAL_REQUIRED", "Choose an existing interval"))?;
            if index == 0 && s.ranges.len() > 1 {
                return Err(conflict(
                    "BASE_INTERVAL_REQUIRED",
                    "The lowest interval must remain anchored to the scale minimum",
                ));
            }
            s.ranges.remove(index);
        }
        if s.ranges.is_empty() && protected {
            return Err(conflict(
                "GRADE_SCALE_INCOMPLETE",
                "A used or default scale must remain complete",
            ));
        }
        s.thresholds()?;
        if exists {
            s.revision = Some(revision.checked_add(1).ok_or(Error::Storage)?)
        }
        Ok(s)
    }
}
impl Grade {
    pub fn policy(&self, year: &YearId) -> Option<&GradingPolicy> {
        self.grading_policies
            .iter()
            .filter(|p| p.academic_year_id == *year)
            .max_by_key(|p| p.revision)
    }
    pub fn settings(&self, year: &YearId) -> ReportSetting {
        self.report_settings
            .iter()
            .find(|s| s.academic_year_id == *year)
            .cloned()
            .unwrap_or_else(|| ReportSetting {
                academic_year_id: year.clone(),
                revision: 0,
                pass_threshold: None,
            })
    }
    pub fn revise_settings(&mut self, mut settings: ReportSetting) -> Result<()> {
        settings.revision = settings.revision.checked_add(1).ok_or(Error::Storage)?;
        self.report_settings
            .retain(|s| s.academic_year_id != settings.academic_year_id);
        self.report_settings.push(settings);
        self.short_name = Some(academic::short_name(
            &self.name,
            self.short_name.as_deref(),
        )?);
        Ok(())
    }
}
impl ProgressCursor {
    pub fn phase(phase: &str) -> Self {
        Self {
            phase: phase.into(),
            class_id: String::new(),
            assessment_id: String::new(),
            after_id: String::new(),
        }
    }
}
impl PolicyEdit {
    pub fn apply(&self, level: &mut Grade, scale: Option<GradeScale>, work: String) -> Result<()> {
        let prev = level.policy(&self.academic_year_id);
        if let Some(scale) = scale {
            if prev.map_or(0, |p| p.revision) != self.expected_revision
                || self
                    .expected_scale_revision
                    .is_some_and(|n| n != scale.revision.unwrap_or_default())
            {
                return Err(conflict(
                    "GRADING_REVISION_CONFLICT",
                    "Reload this grading configuration before saving",
                ));
            }
            if scale.min_score != 0.
                || scale.max_score <= 0.
                || scale.ranges.is_empty()
                || scale.interval_convention.as_deref() != Some("continuous")
            {
                return Err(Error::Invalid(
                    "Apply a complete continuous scale starting at zero",
                ));
            }
            if prev.is_none_or(|p| !p.scale.same_rules(&scale)) {
                if self.confirmed != Some(true) {
                    return Err(conflict(
                        "GRADING_CONFIRMATION_REQUIRED",
                        "Confirm recalculation for the current academic year",
                    ));
                }
                level.grading_policies.push(GradingPolicy {
                    academic_year_id: self.academic_year_id.clone(),
                    scale,
                    revision: self
                        .expected_revision
                        .checked_add(1)
                        .ok_or(Error::Storage)?,
                    status: Some("updating".into()),
                    work_id: Some(work),
                    cursor: Some(ProgressCursor::phase("marks")),
                    failure_code: None,
                });
            }
        } else {
            let rev = prev
                .filter(|p| {
                    p.revision == self.expected_revision && p.status.as_deref() != Some("completed")
                })
                .ok_or_else(|| {
                    conflict(
                        "GRADING_RETRY_CONFLICT",
                        "This configuration no longer requires an update",
                    )
                })?
                .revision;
            let policy = level
                .grading_policies
                .iter_mut()
                .find(|p| p.academic_year_id == self.academic_year_id && p.revision == rev)
                .ok_or(Error::Storage)?;
            policy.work_id = Some(work);
            policy.status = Some("updating".into());
            policy.failure_code = None;
        }
        level.short_name = Some(academic::short_name(
            &level.name,
            level.short_name.as_deref(),
        )?);
        Ok(())
    }
}
impl ModuleEdit {
    pub fn build(
        &self,
        old: Option<&ReportModule>,
        level: &Grade,
        year: &YearId,
        now: Instant,
    ) -> Result<ReportModule> {
        let mode = self
            .weighting_mode
            .as_deref()
            .unwrap_or("subject_coefficients");
        if self.order == 0
            || !matches!(mode, "subject_coefficients" | "explicit")
            || self.explicit_weight.is_some_and(|w| w <= 0.)
            || (mode == "explicit") != self.explicit_weight.is_some()
        {
            return Err(Error::Invalid("Invalid module order or weight"));
        }
        let name = required(&self.name)?;
        let short_name = academic::short_name(
            &name,
            self.short_name
                .as_deref()
                .or(old.map(|r| r.short_name.as_str())),
        )?;
        Ok(ReportModule {
            id: required(&self.id)?,
            school_id: level.school_id.clone(),
            grade_level_id: level.id.clone(),
            academic_year_id: year.clone(),
            name,
            short_name,
            order: self.order,
            weighting_mode: mode.into(),
            explicit_weight: self.explicit_weight,
            created_at: old.map_or(now, |r| r.created_at),
        })
    }
}
