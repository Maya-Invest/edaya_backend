use super::*;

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
    /// Show the proposal and write nothing. Neither of these two fields is part
    /// of the planning inputs, so a proposal and its acceptance share a revision.
    #[serde(default, skip_serializing)]
    pub preview: bool,
    /// The revision of the proposal being accepted.
    #[serde(default, skip_serializing)]
    pub expected_revision: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Settings {
    pub weekly: bool,
    pub strict: bool,
    pub exclude_breaks: bool,
    pub(super) gap: u32,
    pub(super) preferred: std::collections::BTreeSet<String>,
    pub(super) allow_unassigned: bool,
    pub(super) fallback: bool,
    pub(super) min: usize,
    pub(super) max: usize,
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
