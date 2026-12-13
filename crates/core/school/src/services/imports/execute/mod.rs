use super::*;
use crate::domain::{OfferingId, StudentId, imports::ImportKind::*, people::intake::LabelKind};
use crate::services::{
    academics::{curriculum, teaching},
    enrollment::placement,
    finance,
    onboarding::link::Issuer,
    people::{self, family, intake, staff},
    school_life::logbook,
};
use preview::{REL, annual, instants, pick, project, registration, remove};

mod batch;
mod rows;

pub use batch::{advance, failed};
use rows::apply;
