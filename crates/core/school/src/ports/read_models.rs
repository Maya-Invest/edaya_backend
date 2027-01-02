//! Dashboards, home, directory, profiles and scoped record queries.
use crate::domain::{
    onboarding::link, people::family, read_models::projections::Source, school_life::attendance,
};
use crate::{
    domain::{
        academics::catalog::{Grade, Period, PeriodDefinition, StaffMember},
        access::authorization::StudentScope,
        people::family::Guardian,
        read_models::{
            dashboard::{Request, Snapshot},
            directory::{ClassScope, Guardians, Page, Query as DirectoryQuery},
            home::{Event, Highlights},
        },
        *,
    },
    ports::people::Catalog,
};
use edaya_kernel::projections::Batch;

pub struct Access {
    pub students: StudentScope,
    pub attendance: StudentScope,
    pub enrollment: StudentScope,
    pub classes: Vec<ClassId>,
    pub staff: bool,
    pub reports: bool,
    pub finance: bool,
    pub discipline: bool,
    pub assessments: bool,
    pub grades: bool,
    pub calendar: bool,
    pub photos: bool,
}

pub trait Dashboard: StaffCatalog {
    fn snapshot(&self, query: &Request, at: Instant, access: Access) -> Result<Snapshot>;
}

pub struct Window {
    pub student: StudentId,
    pub year: YearId,
    pub start: Instant,
    pub end: Instant,
    pub now: Instant,
    /// The start of the school day that contains `now`.
    pub today: Instant,
}

pub trait Home: Catalog {
    fn highlights(
        &self,
        profile: &Profile,
        range: &Window,
        class: Option<&ClassId>,
    ) -> Result<Highlights>;
    fn timetable(&self, range: &Window) -> Result<Vec<Event>>;
    /// Say where each event takes place. Only the store of a school year knows it.
    fn place(&self, events: &mut [Event]) -> Result<()>;
}

use std::collections::BTreeMap;

pub trait StaffCatalog: Catalog {
    fn staff(&self, id: &ActorId) -> Result<Option<StaffMember>>;
    fn periods(&self) -> Result<Vec<Period>>;
    fn definitions(&self) -> Result<Vec<PeriodDefinition>>;
    fn grades(&self) -> Result<Vec<Grade>>;
    fn classes(&self) -> Result<Vec<Class>>;
    fn totals(&self) -> Result<Population>;
    fn active_counts(&self, ids: &[ClassId]) -> Result<BTreeMap<String, u64>>;
}

#[derive(Default)]
pub struct Population {
    pub students: u64,
    pub guardians: u64,
    pub staff: u64,
    pub teachers: u64,
}

pub struct MetricsScope {
    pub grades: Vec<ClassId>,
    pub attendance: Vec<ClassId>,
}

pub trait ProfileReads: Reader {
    fn guardian_page(
        &self,
        q: &Guardians,
        access: &Selection,
        students: Option<&Selection>,
    ) -> Result<(u64, Vec<Guardian>)>;
    fn metrics(
        &self,
        id: &StudentId,
        scope: Option<&ClassScope>,
        access: MetricsScope,
    ) -> Result<(f64, Option<f64>)>;
}

#[derive(Clone, Copy, PartialEq)]
pub enum Collection {
    Invitations,
    Guardians,
    Links,
    Students,
    Enrollments,
    Marks,
    Sheets,
}

#[derive(Clone, Copy)]
pub enum Comparison {
    Equal,
    NotEqual,
    Less,
    Greater,
    AtMost,
    AtLeast,
}

pub enum Condition {
    Flag(&'static str, bool),
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Compare(&'static str, Comparison, String),
    In(&'static str, Vec<String>),
    Contains(&'static str, String),
    Exists(&'static str),
}

pub struct Query {
    pub filter: Condition,
    pub order: Vec<(&'static str, bool)>,
    pub offset: u32,
    pub limit: u32,
    pub count: bool,
}

pub struct Selection {
    pub guardian: Option<ActorId>,
    pub scope: StudentScope,
    pub enrollment_scopes: Vec<(YearId, StudentScope)>,
}

pub enum Records {
    Invitations(Vec<link::Invite>),
    Guardians(Vec<family::Guardian>),
    Links(Vec<family::GuardianLink>),
    Students(Vec<Student>),
    Enrollments(Vec<Enrollment>),
    Marks(Vec<attendance::Record>),
    Sheets(Vec<attendance::Sheet>),
    Count(u64),
}

pub trait Reader: StaffCatalog {
    fn records(&self, collection: Collection, scope: Selection, query: Query) -> Result<Records>;
}

pub type YearScopes = Vec<(YearId, StudentScope)>;

pub struct Visibility {
    pub students: StudentScope,
    pub attendance: YearScopes,
    pub enrollments: YearScopes,
    pub guardians: StudentScope,
    pub grades: YearScopes,
    pub classes: Vec<ClassId>,
    pub year: YearId,
}

pub trait Directory: StaffCatalog {
    fn student_page(&self, query: &DirectoryQuery, scope: &Visibility) -> Result<Page>;
    fn class_members(&self, query: &DirectoryQuery, scope: &Visibility) -> Result<Vec<StudentId>>;
}

pub trait SchoolChanges {
    fn seen(&self, at: Instant) -> Result<bool>;
    fn changes(&self, school: &SchoolId) -> Result<Option<Batch>>;
    fn acknowledge(&self, through: u64) -> Result<()>;
    fn operation(&self, id: &str) -> Result<Option<Source>>;
    fn resolved(&self, id: &str) -> Result<()>;
    fn expire_details(&self, before: Instant) -> Result<bool>;
}
