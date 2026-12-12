#![forbid(unsafe_code)]
pub mod access;
pub mod communications;
pub mod curriculum;
pub mod documents;
pub mod feedback;
pub mod files;
pub mod finance;
pub mod imports;
pub mod intake;
pub mod planning;
pub mod scheduling;
pub mod school_life;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt::{self, Display};

pub mod academic;
pub mod accounts;
pub mod assessments;
pub mod calendar;
pub mod catalog;
pub mod claims;
pub mod conversation;
pub mod corrections;
pub mod delivery;
pub mod dispatch;
pub mod enrollment;
pub mod grading;
pub mod incidents;
pub mod integration;
pub mod invitation;
pub mod link;
pub mod logbook;
pub mod messaging;
pub mod onboarding;
pub mod projection;
pub mod quick_code;
pub mod register;
pub mod results;
pub mod staff;
pub mod support;
pub use catalog::{AcademicYear, School};
pub mod family;
pub mod people;
pub use enrollment::*;

pub type Instant = DateTime<Utc>;

fn serialize_instant<S: serde::Serializer>(
    at: &Instant,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(&at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    DroppedSubjects(Vec<participation::Dropped>),
    Suspended,
    Unauthorized,
    Forbidden,
    Missing,
    Invalid(&'static str),
    Conflict(&'static str, String),
    Storage,
}

macro_rules! id {
    ($($name:ident),+ $(,)?) => {$(
        #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from="String")]
        pub struct $name(String);
        impl TryFrom<String> for $name {
            type Error = &'static str;
            fn try_from(raw:String) -> std::result::Result<Self,Self::Error> {
                let trimmed=raw.trim();
                if trimmed.is_empty() || trimmed.contains('\0') { Err("Invalid identifier") }
                else { Ok(Self(trimmed.to_owned())) }
            }
        }
        impl $name {
            pub fn new(value:&str)->Result<Self>{ Self::try_from(value.to_owned()).map_err(Error::Invalid) }
            pub fn as_str(&self) -> &str { &self.0 }
        }
        impl Display for $name {
            fn fmt(&self, f:&mut fmt::Formatter<'_>)->fmt::Result {self.0.fmt(f)}
        }
    )+};
}
id!(
    SchoolId,
    YearId,
    StudentId,
    ClassId,
    GradeId,
    EnrollmentId,
    ActorId,
    SubjectId
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Staff,
    Teacher,
    Guardian,
    Student,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Assurance {
    Standard,
    Verified,
    Strong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherScope {
    pub school_id: SchoolId,
    pub teacher_id: ActorId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Principal {
    pub subject: SubjectId,
    pub assurance: Assurance,
    pub teacher_scope: Option<TeacherScope>,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AttendanceMode {
    Daily,
    Session,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Class {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "people::optional_instant"
    )]
    pub created_at: Option<Instant>,
    pub id: ClassId,
    pub school_id: SchoolId,
    pub academic_year_id: YearId,
    pub grade_level_id: GradeId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homeroom_staff_id: Option<ActorId>,
    pub grade_order: i32,
    pub capacity: Option<u32>,
    pub attendance_mode: AttendanceMode,
}
impl Class {
    pub fn check_capacity(&self, occupied: u32) -> Result<()> {
        if self.capacity.is_some_and(|cap| occupied >= cap) {
            Err(Error::Conflict(
                "CLASS_GROUP_CAPACITY_EXCEEDED",
                format!(
                    "Class group {} has reached its enrollment capacity",
                    self.id
                ),
            ))
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Student {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_full_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global_identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place_of_birth: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nationality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::people::optional_instant")]
    pub birth_date: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::people::optional_instant")]
    pub enrollment_date: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<SubjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::people::optional_instant")]
    pub created_at: Option<Instant>,
    pub id: StudentId,
    pub school_id: SchoolId,
    pub first_name: String,
    pub last_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo_url: Option<String>,
    pub status: String,
}
impl Student {
    pub fn check_active(&self) -> Result<()> {
        if self.status != "active" {
            return Err(Error::Conflict(
                "STUDENT_NOT_ACTIVE",
                format!("Student {} is not active and cannot be enrolled", self.id),
            ));
        }
        Ok(())
    }
}
pub mod attendance;
id!(SheetId, LessonId, OfferingId, AcademicSubjectId);
pub mod platform;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub kind: Kind,
    pub actor_id: ActorId,
    pub school_id: SchoolId,
    pub school_name: String,
    pub school_short_name: String,
}
pub mod dashboard;
pub mod directory;
pub mod home;
pub mod participation;
pub mod teaching;
pub fn request_id(value: &mut String) -> Result<()> {
    *value = value.trim().into();
    if value.is_empty() || value.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid request ID"));
    }
    Ok(())
}
