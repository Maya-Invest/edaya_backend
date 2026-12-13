use crate::domain::*;
pub use edaya_kernel::{Assurance, Kind, Principal, TeacherScope};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Scope {
    School,
    All {
        grain: String,
    },
    ClassGroup {
        class_group_id: ClassId,
    },
    GradeLevel {
        grade_level_id: GradeId,
    },
    Student {
        student_id: StudentId,
    },
    Assessment {
        assessment_id: String,
        class_group_id: ClassId,
        class_subject_id: OfferingId,
    },
    LessonSession {
        lesson_session_id: LessonId,
        class_group_id: ClassId,
        class_subject_id: OfferingId,
    },
    Subject {
        grade_level_id: GradeId,
        #[serde(skip_serializing_if = "Option::is_none")]
        class_group_id: Option<ClassId>,
        #[serde(skip_serializing_if = "Option::is_none")]
        subject_id: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub permission: String,
    pub source: String,
    pub scopes: Vec<Scope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub academic_year_id: Option<YearId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<Instant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub subject_id: SubjectId,
    pub school_id: SchoolId,
    pub kind: Kind,
    pub actor_id: ActorId,
    pub grants: Vec<Grant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub kind: Kind,
    pub actor_id: ActorId,
    pub school_id: SchoolId,
    pub school_name: String,
    pub school_short_name: String,
}
