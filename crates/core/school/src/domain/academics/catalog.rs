use crate::domain::*;
fn enabled() -> bool {
    true
}
fn one() -> u32 {
    1
}
fn weekly() -> String {
    "weekly".into()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct School {
    pub id: SchoolId,
    pub name: String,
    pub time_zone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finance_currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_subject_id: Option<SubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_owner_staff_id: Option<ActorId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub postal_address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub school_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuing_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo_attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crest_attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stamp_attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signature_attachment_id: Option<String>,

    #[serde(default)]
    pub enforce_schedule_conflicts: bool,
    #[serde(default = "enabled")]
    pub timetable_enforce_workload_fulfillment: bool,
    #[serde(default = "enabled")]
    pub timetable_exclude_break_slots: bool,
    #[serde(default = "one")]
    pub timetable_min_day_gap_same_subject: u32,
    #[serde(default)]
    pub timetable_preferred_period_definition_ids: Vec<String>,
    #[serde(default)]
    pub timetable_allow_unassigned_teacher_placements: bool,
    #[serde(default)]
    pub timetable_use_homeroom_teacher_fallback: bool,
    #[serde(default = "weekly")]
    pub timetable_generation_mode: String,
    #[serde(default = "one")]
    pub timetable_min_period_span: u32,
    #[serde(default = "one")]
    pub timetable_max_period_span: u32,
    #[serde(default)]
    pub issuance_asset_version: u32,
    #[serde(default)]
    pub public_branding_purposes: Vec<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcademicYear {
    pub id: YearId,
    pub school_id: SchoolId,
    pub name: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub start_date: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub end_date: Instant,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffMember {
    pub id: ActorId,
    pub school_id: SchoolId,
    pub first_name: String,
    pub last_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<SubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification_phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by_subject_id: Option<SubjectId>,
    pub account_kind: String,
    #[serde(default)]
    pub service_elevated: bool,
    pub is_active: bool,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub onboarding_wizard_completed_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onboarding_max_reached_step: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_role: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Period {
    pub id: String,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(rename = "type")]
    pub period_type: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub start_date: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub end_date: Instant,
    #[serde(default)]
    pub is_published: bool,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeriodDefinition {
    pub id: String,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub day_of_week: String,
    pub order: u32,
    pub start_time: String,
    pub end_time: String,
    #[serde(default)]
    pub is_break: bool,
    pub is_teaching_slot: bool,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grade {
    pub id: GradeId,
    pub school_id: SchoolId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub order: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cycle: Option<String>,
    #[serde(default)]
    pub report_settings: Vec<ReportSetting>,
    #[serde(default)]
    pub grading_policies: Vec<GradingPolicy>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReportSetting {
    pub academic_year_id: YearId,
    #[serde(default)]
    pub revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pass_threshold: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GradingPolicy {
    pub academic_year_id: YearId,
    pub revision: u32,
    pub scale: GradeScale,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<ProgressCursor>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProgressCursor {
    pub phase: String,
    #[serde(default)]
    pub class_id: String,
    #[serde(default)]
    pub assessment_id: String,
    #[serde(default)]
    pub after_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GradeScale {
    pub id: String,
    pub school_id: SchoolId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    pub min_score: f64,
    pub max_score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal_places: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounding_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_convention: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<Instant>,
    pub ranges: Vec<ScoreRange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScoreRange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub letter: String,
    pub min_score: f64,
    pub max_score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpretation: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Onboarding {
    pub wizard_completed: bool,
    pub max_reached_step: u8,
    pub school_step_submitted: bool,
    pub structure_step_submitted: bool,
}
impl StaffMember {
    pub fn onboarding(&self, school: &School, has_years: bool, has_grades: bool) -> Onboarding {
        let owner = school.owner_subject_id.is_some() && school.owner_subject_id == self.subject_id;
        let completed =
            !owner || self.onboarding_wizard_completed_at.is_some() || (has_years && has_grades);
        let minimum = if completed {
            4
        } else if has_grades {
            3
        } else if has_years {
            2
        } else {
            1
        };
        Onboarding {
            wizard_completed: completed,
            max_reached_step: self
                .onboarding_max_reached_step
                .unwrap_or(1)
                .clamp(minimum, 4),
            school_step_submitted: !owner || has_years,
            structure_step_submitted: has_grades,
        }
    }
}
