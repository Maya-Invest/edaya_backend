//! Local recovery details stay in School. Platform only receives a fault and ticket.
use crate::domain::{GradeId, YearId};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub enum Source {
    Document(String),
    Grading(GradeId, YearId),
}
impl Source {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Document(_) => "document.render",
            Self::Grading(..) => "grading.recalculate",
        }
    }
}
