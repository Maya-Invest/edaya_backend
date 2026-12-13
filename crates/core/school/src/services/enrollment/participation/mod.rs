use crate::domain::{academics::teaching, school_life::attendance};
use crate::domain::{enrollment::participation::*, *};
use crate::ports::enrollment::{Selections, Subjects};

use crate::domain::academics::{
    catalog::Period,
    teaching::{ClassSubject, Program},
};
use crate::domain::access::authorization::Actor;
use crate::{ports::timetable::LessonScope, services::Session};

mod placement;
mod queries;
mod selections;

pub(crate) use placement::withdraw;
pub use placement::{Carry, admit, close, transfer_choices};
pub use queries::{Roster, StudentSubjects, roster, rows, student};
pub(crate) use selections::invalidate;
pub use selections::manage;
use selections::subject;
