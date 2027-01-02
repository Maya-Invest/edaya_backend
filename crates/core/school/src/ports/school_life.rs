//! Attendance, justifications, incidents, logbooks, health and notes.
use crate::{
    domain::{
        academics::teaching::ClassSubject,
        school_life::{
            CalendarEntry, Health, Note,
            attendance::{Action, Lesson, Record, Sheet, Submit},
            incidents::{
                Applied, DisciplinaryAction, Edit, Follow, Incident, Involvement,
                State as IncidentsState, Takeover,
            },
            logbook::{
                ChapterLink, Entry, Matter, PageQuery, Save, State as LogbookState, Summary,
                Validate,
            },
            register::{History, Page},
        },
        *,
    },
    ports::{
        corrections::Corrections,
        enrollment::{Rosters, Subjects},
        people::Registry,
        read_models::{Reader, YearScopes},
        timetable::Calendar,
    },
};

/// All reads and writes, including the receipt, execute in one school transaction.
pub trait Attendance: Rosters {
    fn lesson(&self, id: &LessonId) -> Result<Lesson>;
    fn sheet(&self, id: &SheetId) -> Result<Option<Sheet>>;
    fn daily_sheets(&self, id: &ClassId) -> Result<Vec<Sheet>>;
    fn participants(
        &self,
        class: &ClassId,
        at: Instant,
        offering: Option<&OfferingId>,
    ) -> Result<Vec<StudentId>>;
    fn students(&self, ids: &[StudentId]) -> Result<Vec<Student>>;
    fn records(&self, id: &SheetId) -> Result<Vec<Record>>;
    fn receipt(&self, profile: &Profile, action: Action, command: &Submit)
    -> Result<Option<Sheet>>;
    fn save(
        &self,
        profile: &Profile,
        action: Action,
        command: &Submit,
        sheet: &Sheet,
    ) -> Result<()>;
}

pub trait Register: Corrections + Reader {
    fn history_page(&self, q: &Page, marks: &YearScopes, labels: &YearScopes) -> Result<History>;
    fn sheet_mark(&self, sheet: &SheetId, student: &StudentId) -> Result<Record>;
    fn justify(&self, row: &Record) -> Result<()>;
}

#[derive(Clone, Copy)]
pub enum IncidentCommand<'a> {
    Edit(&'a Edit),
    Follow(&'a Follow),
    Takeover(&'a Takeover),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IncidentEntity {
    Incidents,
    Involvements,
    Applied,
}

pub enum IncidentRows {
    Incidents(Vec<Incident>),
    Involvements(Vec<Involvement>),
    Applied(Vec<Applied>),
    Count(u64),
}

pub trait Incidents: Logbook {
    fn incident(&self, id: &str) -> Result<Option<Incident>>;
    fn visible_incident(
        &self,
        classes: &[ClassId],
        include_unassigned: bool,
        id: &str,
    ) -> Result<Option<Incident>>;
    fn incident_page(
        &self,
        classes: &[ClassId],
        include_unassigned: bool,
        entity: IncidentEntity,
        query: crate::ports::read_models::Query,
    ) -> Result<IncidentRows>;
    fn store_incident(&self, row: &Incident) -> Result<()>;
    fn delete_incident(&self, id: &str) -> Result<()>;
    fn participants_of(&self, ids: &[String]) -> Result<Vec<Involvement>>;
    fn involvement(&self, id: &str) -> Result<Option<Involvement>>;
    fn store_involvement(&self, row: &Involvement) -> Result<()>;
    fn notify_involvement(&self, actor: &Profile, row: &Involvement, now: Instant) -> Result<()>;
    fn delete_involvement(&self, id: &str) -> Result<()>;
    fn action_catalog(&self) -> Result<Vec<DisciplinaryAction>>;
    fn store_action(&self, row: &DisciplinaryAction) -> Result<()>;
    fn remove_action(&self, id: &str) -> Result<()>;
    fn action_in_use(&self, id: &str) -> Result<bool>;
    fn sanctions(&self, ids: &[String]) -> Result<Vec<Applied>>;
    fn applied_action(&self, id: &str) -> Result<Option<Applied>>;
    fn store_applied(&self, row: &Applied) -> Result<()>;
    fn incident_state(&self, id: &str) -> Result<Option<IncidentsState>>;
    fn save_incident_state(&self, row: &IncidentsState) -> Result<()>;
    fn incident_replay(
        &self,
        p: &Profile,
        cmd: IncidentCommand<'_>,
    ) -> Result<Option<IncidentsState>>;
    fn incident_commit(
        &self,
        p: &Profile,
        cmd: IncidentCommand<'_>,
        state: &IncidentsState,
        now: Instant,
    ) -> Result<()>;
    fn authored(
        &self,
        teacher: &ActorId,
        class: &ClassId,
        before: Option<(Instant, String)>,
    ) -> Result<Vec<(Incident, bool)>>;
}

pub trait SchoolLife: Registry {
    fn calendar_events(&self, year: Option<&YearId>) -> Result<Vec<CalendarEntry>>;
    fn calendar_event(&self, id: &str) -> Result<Option<CalendarEntry>>;
    fn put_event(&self, event: &CalendarEntry) -> Result<()>;
    fn drop_event(&self, id: &str) -> Result<()>;
    fn notes_in(&self, scope: &YearScopes, student: Option<&StudentId>) -> Result<Vec<Note>>;
    fn health_in(&self, scope: &YearScopes) -> Result<Vec<Health>>;
    fn note(&self, id: &str) -> Result<Option<Note>>;
    fn put_note(&self, note: &Note) -> Result<()>;
    fn profile_for_student(&self, student: &StudentId) -> Result<Option<Health>>;
    fn health_by_id(&self, id: &str) -> Result<Option<Health>>;
    fn put_health(&self, profile: &Health) -> Result<()>;
}

#[derive(Clone, Copy)]
pub enum LogbookCommand<'a> {
    Save(&'a Save),
    Validate(&'a Validate),
}

pub trait Logbook: Calendar + Subjects + Registry {
    fn matters(&self, subjects: &[AcademicSubjectId]) -> Result<Vec<Matter>>;
    fn chapter(&self, id: &str) -> Result<Option<Matter>>;
    fn store_chapter(&self, row: &Matter) -> Result<()>;
    fn remove_chapter(&self, id: &str) -> Result<()>;
    fn chapter_links(&self, offerings: &[OfferingId]) -> Result<Vec<ChapterLink>>;
    fn chapter_link(&self, id: &str) -> Result<Option<ChapterLink>>;
    fn store_linked_chapter(&self, row: &ChapterLink) -> Result<()>;
    fn unlink_chapter(&self, id: &str) -> Result<()>;
    fn store_offering(&self, row: &ClassSubject) -> Result<()>;
    fn progress(&self, lessons: &[LessonId]) -> Result<Vec<Entry>>;
    fn chapter_events(&self, link: &str) -> Result<Vec<(Instant, Option<bool>)>>;
    fn store_progress(&self, row: &Entry) -> Result<()>;
    fn remove_progress(&self, id: &str) -> Result<()>;
    fn logbook_state(&self, lesson: &LessonId) -> Result<Option<LogbookState>>;
    fn store_state(&self, row: &LogbookState) -> Result<()>;
    fn logbook_replay(
        &self,
        actor: &Profile,
        input: LogbookCommand<'_>,
    ) -> Result<Option<Vec<LogbookState>>>;
    fn logbook_commit(
        &self,
        actor: &Profile,
        input: LogbookCommand<'_>,
        states: &[LogbookState],
    ) -> Result<()>;
    fn summary_page(
        &self,
        school: &SchoolId,
        q: &PageQuery,
        before: Option<(Instant, LessonId)>,
    ) -> Result<Vec<Summary>>;
}
