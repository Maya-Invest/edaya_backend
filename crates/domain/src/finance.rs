//! Integer amounts in the school's currency. The public API accepts JavaScript numbers.
//! Limit all intermediate balances to exact integers in that representation.
use super::*;
mod charges;
mod ledger;
pub const MAX_AMOUNT: i64 = 9_007_199_254_740_991;
pub fn fail(code: &'static str, detail: impl Into<String>) -> Error {
    Error::Conflict(code, detail.into())
}
pub fn amount(v: i64) -> Result<i64> {
    if !(0..=MAX_AMOUNT).contains(&v) {
        return Err(Error::Invalid("Invalid monetary amount"));
    }
    Ok(v)
}
pub fn sum(values: impl IntoIterator<Item = i64>) -> Result<i64> {
    values
        .into_iter()
        .try_fold(0i64, |total, v| amount(total + amount(v)?))
}
pub fn clean(value: &str) -> Result<String> {
    let s = value.trim();
    if s.is_empty() || s.contains('\0') {
        return Err(Error::Invalid("Required finance text is missing"));
    }
    Ok(s.to_owned())
}
fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(d).map(Some)
}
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
        serialize_with = "crate::people::optional_instant"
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
        serialize_with = "crate::people::optional_instant"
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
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
    #[serde(serialize_with = "crate::serialize_instant")]
    pub enrolled_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub cancelled_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellation_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled_by_id: Option<ActorId>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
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
        serialize_with = "crate::people::optional_instant"
    )]
    pub due_date: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Withdraw {
    pub enrollment_id: String,
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Installment {
    pub id: String,
    pub label: String,
    pub expected_amount: i64,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub due_date: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Charge {
    pub id: String,
    pub school_id: SchoolId,
    pub student_id: StudentId,
    pub enrollment_id: String,
    pub academic_year_id: YearId,
    pub label: String,
    pub expected_amount: i64,
    pub allocated_amount: i64,
    pub adjustment_amount: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjustment_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjusted_by_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub adjusted_at: Option<Instant>,
    pub waiver_amount: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiver_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waived_by_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub waived_at: Option<Instant>,
    pub currency: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub due_date: Option<Instant>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellation_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled_by_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub cancelled_at: Option<Instant>,
    pub installments: Vec<Installment>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reduction {
    pub request_id: String,
    pub charge_id: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjustment_amount: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiver_amount: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub id: String,
    pub school_id: SchoolId,
    pub account_id: String,
    pub academic_year_id: YearId,
    pub kind: String,
    pub amount: i64,
    pub currency: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub payment_date: Instant,
    pub method: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub recorded_by_id: ActorId,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub reversed_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reversed_by_id: Option<ActorId>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub school_id: SchoolId,
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    pub currency: String,
    pub available_balance: i64,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::people::optional_instant"
    )]
    pub updated_at: Option<Instant>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub school_id: SchoolId,
    pub account_id: String,
    pub direction: String,
    pub amount: i64,
    pub currency: String,
    pub source_kind: String,
    pub source_id: String,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub effective_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub recorded_at: Instant,
    pub resulting_available_balance: i64,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Allocation {
    pub id: String,
    pub school_id: SchoolId,
    pub account_id: String,
    pub charge_id: String,
    pub amount: i64,
    pub currency: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caused_by_payment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverses_allocation_id: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub effective_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub recorded_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub charge_id: String,
    pub amount: i64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub charge_id: String,
    pub amount: i64,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub account_id: String,
    pub available_before: i64,
    pub available_after: i64,
    pub allocations: Vec<Line>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AllocationPlan {
    pub account_id: String,
    pub allocation: Plan,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Apply {
    pub id: String,
    pub account_id: String,
    pub allocation: Plan,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    pub amount: i64,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub payment_date: Instant,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allocation: Option<Plan>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReversePayment {
    pub payment_id: String,
    #[serde(default)]
    pub reverse_allocation_ids: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReverseAllocation {
    pub allocation_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub school_id: SchoolId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charge_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class_group_id: Option<ClassId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FamilyPage {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_id: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum Outcome {
    Id(String),
    Ids(Vec<String>),
    Applied(Preview),
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub catalog_service_id: String,
    pub academic_year_id: YearId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub student_id: Option<StudentId>,
    pub trigger: String,
    pub triggered_by_id: ActorId,
    pub configuration_revision: String,
    pub status: String,
    pub cursor: String,
    pub created_count: u32,
    pub skipped_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Retry {
    pub run_id: String,
    pub request_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatusOption {
    pub id: String,
    pub label: String,
    pub is_active: bool,
}
