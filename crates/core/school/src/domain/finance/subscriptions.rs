use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(
    tag = "mode",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Automatic {
    #[default]
    Off,
    All,
    Matching {
        grade_level_ids: Option<Vec<GradeId>>,
        placement_status_ids: Option<Vec<String>>,
    },
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Plan {
    #[default]
    AccountOnly,
    Fifo,
    Targeted {
        targets: Vec<Target>,
    },
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Adjust,
    Waive,
    Cancel,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Create,
    Edit,
    Activate,
    Archive,
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub label: String,
    pub percentage: f64,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub due_date: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Terms {
    pub kind: String,
    #[serde(default)]
    pub installments: Vec<Part>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub single_due_date: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub id: String,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub name: String,
    pub short_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub category: String,
    pub auto_billing: Automatic,
    pub billing_kind: String,
    pub default_price: i64,
    pub currency: String,
    pub billing_terms: Terms,
    pub status: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServiceEdit {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        default,
        deserialize_with = "nullable"
    )]
    pub description: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_billing: Option<Automatic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_price: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_terms: Option<Terms>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Agreement {
    pub catalog_service_id: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub price: i64,
    pub billing_kind: String,
    pub billing_terms: Terms,
    pub installment_templates: Vec<Part>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Automation {
    pub run_id: String,
    pub trigger: String,
    pub triggered_by_id: String,
    pub configuration_revision: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub id: String,
    pub school_id: SchoolId,
    pub student_id: StudentId,
    pub catalog_service_id: String,
    pub academic_year_id: YearId,
    pub status: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automation: Option<Automation>,
    pub accepted_terms: Agreement,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub enrolled_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub cancelled_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellation_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled_by_id: Option<ActorId>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Enroll {
    pub id: String,
    pub catalog_service_id: String,
    pub student_ids: Vec<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_override: Option<i64>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub due_date: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Withdraw {
    pub enrollment_id: String,
    pub reason: String,
}
