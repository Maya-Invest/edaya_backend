use super::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fmt::{self, Display};

macro_rules! id {
    ($($name:ident),+ $(,)?) => {
        $(
            #[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
            #[serde(try_from = "String")]
            pub struct $name(String);

            impl TryFrom<String> for $name {
                type Error = &'static str;

                fn try_from(raw: String) -> std::result::Result<Self, Self::Error> {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || trimmed.contains('\0') {
                        Err("Invalid identifier")
                    } else {
                        Ok(Self(trimmed.to_owned()))
                    }
                }
            }

            impl $name {
                pub fn new(value: &str) -> Result<Self> {
                    Self::try_from(value.to_owned()).map_err(Error::Invalid)
                }

                pub fn as_str(&self) -> &str {
                    &self.0
                }
            }

            impl Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    self.0.fmt(f)
                }
            }
        )+
    };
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

id!(SheetId, LessonId, OfferingId, AcademicSubjectId);

pub fn request_id(value: &mut String) -> Result<()> {
    *value = value.trim().into();
    if value.is_empty() || value.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid request ID"));
    }
    Ok(())
}
