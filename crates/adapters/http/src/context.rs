//! Storage capabilities required by the school dispatcher.
use edaya_school::ports::{
    academics::TeachingWrites,
    read_models::{Dashboard, Directory, ProfileReads},
};

pub trait SchoolStore:
    TeachingWrites
    + edaya_school::ports::onboarding::Setup
    + edaya_school::ports::academics::CalendarWrites
    + edaya_school::ports::enrollment::Selections
    + Dashboard
    + Directory
    + ProfileReads
    + edaya_school::ports::school_life::Register
    + edaya_school::ports::assessments::Grading
    + edaya_school::ports::documents::Documents
    + edaya_school::ports::finance::Finance
    + edaya_school::ports::people::Intake
    + edaya_school::ports::timetable::GenerationInputs
    + edaya_school::ports::timetable::LessonReplacement
    + edaya_school::ports::timetable::Scheduling
    + edaya_school::ports::imports::Imports
    + edaya_school::ports::access::Access
    + edaya_school::ports::communications::Communications
    + edaya_school::ports::feedback::Feedback
    + edaya_school::ports::school_life::SchoolLife
    + edaya_school::ports::notifications::Deliveries
    + edaya_school::ports::notifications::Notifications
    + edaya_school::ports::notifications::Devices
    + edaya_school::ports::communications::Threads
{
}

impl<
    T: TeachingWrites
        + edaya_school::ports::onboarding::Setup
        + edaya_school::ports::academics::CalendarWrites
        + edaya_school::ports::enrollment::Selections
        + Dashboard
        + Directory
        + ProfileReads
        + edaya_school::ports::school_life::Register
        + edaya_school::ports::assessments::Grading
        + edaya_school::ports::documents::Documents
        + edaya_school::ports::finance::Finance
        + edaya_school::ports::people::Intake
        + edaya_school::ports::timetable::GenerationInputs
        + edaya_school::ports::timetable::LessonReplacement
        + edaya_school::ports::timetable::Scheduling
        + edaya_school::ports::imports::Imports
        + edaya_school::ports::access::Access
        + edaya_school::ports::communications::Communications
        + edaya_school::ports::feedback::Feedback
        + edaya_school::ports::school_life::SchoolLife
        + edaya_school::ports::notifications::Deliveries
        + edaya_school::ports::notifications::Notifications
        + edaya_school::ports::notifications::Devices
        + edaya_school::ports::communications::Threads,
> SchoolStore for T
{
}
