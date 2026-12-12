//! School import plans use JSON-shaped values because their columns are versioned data.
//! Commands and authorization always dispatch on the closed ImportKind enum.
use crate::{ActorId, Assurance, Error, Instant, Result, SchoolId, SubjectId, YearId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;
mod cells;
pub use cells::*;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, Ord, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    AcademicDisciplines,
    PlacementStatuses,
    Classes,
    Subjects,
    Students,
    Guardians,
    Teachers,
    Staff,
    GuardianRelationships,
    ClassOfferings,
    TeacherAssignments,
    Chapters,
    Billing,
    Payments,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Mode {
    S,
    #[default]
    M,
    O,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Draft,
    Validated,
    Running,
    Completed,
    Cancelled,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pending,
    Created,
    Updated,
    Skipped,
    Unchanged,
    Cancelled,
    Blocked,
    DependencyBlocked,
    Failed,
}
impl Outcome {
    pub fn done(self) -> bool {
        matches!(
            self,
            Self::Created | Self::Updated | Self::Unchanged | Self::Skipped
        )
    }
    pub fn stopped(self) -> bool {
        self != Self::Pending && !self.done()
    }
}
pub type Links = BTreeMap<String, String>;
pub type Counts = BTreeMap<String, u32>;
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub key: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    pub nullable: bool,
    #[serde(default)]
    pub aliases: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub rank: u32,
    pub columns: Vec<Column>,
    pub version: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub staff_member_id: ActorId,
    pub subject_id: SubjectId,
    pub assurance_level: Assurance,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub authenticated_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub approved_at: Instant,
    pub revision: u32,
    pub preview_digest: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub id: String,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub created_by_staff_id: ActorId,
    pub created_by_subject_id: SubjectId,
    pub default_on_existing: Mode,
    pub enrollment_effective_date: Option<String>,
    pub revision: u32,
    pub state: State,
    pub preview_digest: Option<String>,
    pub work_id: Option<String>,
    pub approval: Option<Approval>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub batch_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    #[serde(rename = "type")]
    pub kind: ImportKind,
    pub file_name: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Parsed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    pub headers: Vec<String>,
    pub rows: Vec<Line>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub row: u32,
    pub cells: Vec<Value>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileRevision {
    pub id: String,
    pub file_id: String,
    pub batch_id: String,
    pub school_id: SchoolId,
    #[serde(rename = "type")]
    pub kind: ImportKind,
    pub template_version: u32,
    pub revision: u32,
    pub file_name: String,
    pub storage_key: String,
    pub sha256: String,
    pub headers: Vec<String>,
    #[serde(serialize_with = "crate::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub file_id: String,
    pub revision_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    pub row: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    pub severity: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replacement_columns: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub batch_id: String,
    pub school_id: SchoolId,
    #[serde(rename = "type")]
    pub kind: ImportKind,
    pub source: Source,
    pub raw: Value,
    pub values: Value,
    pub target_id: String,
    pub source_key: String,
    pub effective_mode: Mode,
    pub input_digest: String,
    pub operation_id: String,
    pub dependencies: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_decision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_selections: Option<Links>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_references: Option<Links>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<Collection>,
    pub current: Option<Value>,
    pub proposed: Option<Value>,
    pub expected_digest: Option<String>,
    pub issues: Vec<Issue>,
    pub outcome: Outcome,
    pub result: Option<Value>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub owner_id: String,
    pub member_ids: Vec<String>,
    pub before: Vec<Value>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub batch: Batch,
    pub files: Vec<FileRevision>,
    pub rows: Vec<Row>,
    pub counts: Counts,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub target_id: String,
    pub bound: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

pub fn violation(code: &'static str) -> Error {
    Error::Conflict(code, code.to_owned())
}
impl Batch {
    pub fn mutable(&self) -> Result<()> {
        if self.state == State::Running {
            return Err(violation("IMPORT_BATCH_RUNNING"));
        }
        Ok(())
    }
    pub fn invalidate(&mut self, now: Instant) {
        self.revision += 1;
        self.preview_digest = None;
        self.approval = None;
        self.state = State::Draft;
        self.updated_at = now;
    }
}
impl Issue {
    pub fn error(code: &str) -> Self {
        Self {
            code: code.into(),
            severity: "error".into(),
            column: None,
            candidates: None,
            replacement_columns: None,
        }
    }
    pub fn at(mut self, key: &str) -> Self {
        self.column = Some(key.into());
        self
    }
    pub fn choices(mut self, ids: Vec<String>) -> Self {
        self.candidates = (!ids.is_empty()).then_some(ids);
        self
    }
}
impl From<Error> for Issue {
    fn from(e: Error) -> Self {
        Self::error(match e {
            Error::Forbidden | Error::Unauthorized => "IMPORT_ACCESS_DENIED",
            Error::Conflict(code, _) => code,
            Error::Storage => "IMPORT_TRANSIENT_FAILURE",
            _ => "IMPORT_VALUE_INVALID",
        })
    }
}
impl Row {
    pub fn block(&mut self, issue: Issue) {
        self.outcome = if issue.code == "IMPORT_DEPENDENCY_BLOCKED" {
            Outcome::DependencyBlocked
        } else {
            Outcome::Blocked
        };
        self.issues.push(issue);
    }
}
impl ImportKind {
    pub fn name(self) -> &'static str {
        use ImportKind::*;
        match self {
            AcademicDisciplines => "academicDisciplines",
            PlacementStatuses => "placementStatuses",
            Classes => "classGroups",
            Subjects => "subjects",
            Students => "students",
            Guardians => "guardians",
            Teachers => "teachers",
            Staff => "staffMembers",
            GuardianRelationships => "guardianLinks",
            ClassOfferings => "classSubjects",
            TeacherAssignments => "teacherAssignments",
            Chapters => "subjectMatters",
            Billing => "studentServiceEnrollments",
            Payments => "payments",
        }
    }
    pub fn template(self) -> &'static Template {
        static DEFINITIONS: OnceLock<HashMap<ImportKind, Template>> = OnceLock::new();
        &DEFINITIONS.get_or_init(|| {
            serde_json::from_str(include_str!("../../../compatibility/import-templates.json"))
                .expect("pinned import catalog")
        })[&self]
    }
    pub fn human(self) -> bool {
        matches!(
            self,
            Self::Students | Self::Teachers | Self::Guardians | Self::Staff
        )
    }
    pub fn named(self) -> bool {
        matches!(
            self,
            Self::AcademicDisciplines
                | Self::PlacementStatuses
                | Self::Classes
                | Self::Subjects
                | Self::Chapters
        )
    }
    pub fn business_key(self) -> &'static [&'static str] {
        use ImportKind::*;
        match self {
            Students | Teachers | Guardians | Staff => &["identifier"],
            GuardianRelationships => &["guardianId", "studentId"],
            ClassOfferings => &["classGroupId", "subjectId"],
            TeacherAssignments => &["teacherId", "kind", "classGroupId", "subjectId"],
            Billing => &["studentId", "catalogServiceId"],
            Payments => &["reference"],
            _ => &[],
        }
    }
}
