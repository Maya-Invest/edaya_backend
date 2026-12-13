use super::*;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Installment {
    pub id: String,
    pub label: String,
    pub expected_amount: i64,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub adjusted_at: Option<Instant>,
    pub waiver_amount: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiver_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waived_by_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub waived_at: Option<Instant>,
    pub currency: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub due_date: Option<Instant>,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancellation_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled_by_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub cancelled_at: Option<Instant>,
    pub installments: Vec<Installment>,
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub reversed_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reversed_by_id: Option<ActorId>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
pub struct Entry {
    pub id: String,
    pub school_id: SchoolId,
    pub account_id: String,
    pub direction: String,
    pub amount: i64,
    pub currency: String,
    pub source_kind: String,
    pub source_id: String,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub effective_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub recorded_at: Instant,
    pub resulting_available_balance: i64,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub effective_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub recorded_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
    #[serde(serialize_with = "crate::domain::serialize_instant")]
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
