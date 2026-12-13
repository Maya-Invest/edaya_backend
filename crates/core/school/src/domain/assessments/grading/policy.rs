use super::*;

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
