use crate::{
    Session,
    calendar::{Calendar, LessonScope},
    participation::Subjects,
    people::Registry,
};
use edaya_authorization::Actor;
use edaya_domain::{
    calendar::LessonSession,
    logbook::*,
    teaching::{ClassSubject, Program, Teaching},
    *,
};
use std::slice::from_ref;

#[derive(Clone, Copy)]
pub enum Command<'a> {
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
    fn logbook_state(&self, lesson: &LessonId) -> Result<Option<State>>;
    fn store_state(&self, row: &State) -> Result<()>;
    fn logbook_replay(&self, actor: &Profile, input: Command<'_>) -> Result<Option<Vec<State>>>;
    fn logbook_commit(&self, actor: &Profile, input: Command<'_>, states: &[State]) -> Result<()>;
    fn summary_page(
        &self,
        school: &SchoolId,
        q: &PageQuery,
        before: Option<(Instant, LessonId)>,
    ) -> Result<Vec<Summary>>;
}
fn manage(
    repo: &impl Logbook,
    actor: &Actor,
    subject: &AcademicSubjectId,
) -> Result<Vec<ClassSubject>> {
    actor.require_staff(&actor.profile().school_id)?;
    let program = repo.program(actor.year())?;
    let row = program
        .subjects
        .iter()
        .find(|s| s.id == *subject && s.school_id == actor.profile().school_id)
        .ok_or(Error::Forbidden)?;
    if !actor.school_for_year("ACADEMIC_PROGRAM_MANAGE", &row.academic_year_id) {
        return Err(Error::Forbidden);
    }
    Ok(program
        .offerings
        .into_iter()
        .filter(|c| c.subject_id == *subject)
        .collect())
}
fn summarize(repo: &impl Logbook, mut offering: ClassSubject, changed: &[String]) -> Result<()> {
    let matters = repo.matters(from_ref(&offering.subject_id))?;
    let mut links = vec![];
    for mut link in repo.chapter_links(from_ref(&offering.id))? {
        if changed.contains(&link.id) {
            link.refresh(&repo.chapter_events(&link.id)?);
            repo.store_linked_chapter(&link)?;
        }
        let weight = matters
            .iter()
            .find(|c| c.id == link.subject_matter_id)
            .ok_or(Error::Storage)?
            .progress_weight;
        links.push((link, weight));
    }
    offering.summarize(&links);
    repo.store_offering(&offering)
}
pub fn configure(
    repo: &impl Logbook,
    actor: &Actor,
    cmd: ChapterInput,
    now: Instant,
) -> Result<Matter> {
    let offerings = manage(repo, actor, &cmd.subject_id)?;
    let existing = repo.chapter(cmd.id.trim())?;
    let row = cmd.prepare(existing.as_ref(), now)?;
    repo.store_chapter(&row)?;
    for offering in offerings {
        if !repo
            .chapter_links(from_ref(&offering.id))?
            .iter()
            .any(|l| l.subject_matter_id == row.id)
        {
            let link = ChapterLink::mirror(&offering.id, &row.id, now);
            if repo.chapter_link(&link.id)?.is_some() {
                return Err(Error::Conflict(
                    "DUPLICATE_ID",
                    "Chapter link already exists".into(),
                ));
            }
            repo.store_linked_chapter(&link)?;
        }
        summarize(repo, offering, &[])?;
    }
    Ok(row)
}
fn unlink(repo: &impl Logbook, row: &ChapterLink) -> Result<()> {
    if !repo.chapter_events(&row.id)?.is_empty() {
        return Err(Error::Conflict(
            "CLASS_SUBJECT_MATTER_HAS_PROGRESS",
            "Curriculum with recorded progress cannot be deleted".into(),
        ));
    }
    repo.unlink_chapter(&row.id)
}
pub fn remove_link(repo: &impl Logbook, actor: &Actor, id: &str) -> Result<()> {
    let link = repo.chapter_link(id)?.ok_or(Error::Missing)?;
    let chapter = repo
        .chapter(&link.subject_matter_id)?
        .ok_or(Error::Missing)?;
    let offering = manage(repo, actor, &chapter.subject_id)?
        .into_iter()
        .find(|o| o.id == link.class_subject_id)
        .ok_or(Error::Forbidden)?;
    unlink(repo, &link)?;
    summarize(repo, offering, &[])
}
pub fn remove(repo: &impl Logbook, actor: &Actor, id: &str) -> Result<()> {
    let row = repo.chapter(id)?.ok_or(Error::Missing)?;
    for offering in manage(repo, actor, &row.subject_id)? {
        for link in repo
            .chapter_links(from_ref(&offering.id))?
            .iter()
            .filter(|l| l.subject_matter_id == row.id)
        {
            unlink(repo, link)?;
        }
        summarize(repo, offering, &[])?;
    }
    repo.remove_chapter(&row.id)
}
fn scope(ids: Vec<OfferingId>) -> LessonScope {
    LessonScope {
        subjects: ids,
        classes: vec![],
        lessons: vec![],
    }
}
pub(crate) struct Target {
    pub lesson: LessonSession,
    pub class: Class,
    pub offering: ClassSubject,
    pub entries: Vec<Entry>,
    pub state: Option<State>,
}
pub(crate) fn target(
    repo: &impl Logbook,
    actor: &Actor,
    id: &LessonId,
    proposal: Option<&Proposal>,
) -> Result<Target> {
    let mut selected = scope(vec![]);
    selected.lessons.push(id.clone());
    let lesson = repo
        .sessions(&selected, None)?
        .pop()
        .filter(|s| s.school_id == actor.profile().school_id && s.id == *id)
        .ok_or(Error::Forbidden)?;
    let class = repo.class(&lesson.class_group_id)?;
    let program = repo.program(Some(&class.academic_year_id))?;
    let offering = program
        .offerings
        .into_iter()
        .find(|o| o.id == lesson.class_subject_id && o.class_group_id == class.id)
        .ok_or(Error::Forbidden)?;
    if !program.subjects.iter().any(|s| {
        s.id == offering.subject_id
            && s.school_id == lesson.school_id
            && s.academic_year_id == class.academic_year_id
            && s.grade_level_id == class.grade_level_id
    }) {
        return Err(Error::Forbidden);
    }
    let key = if proposal.is_some() {
        "CLASS_LOGBOOK_MANAGE"
    } else {
        "CLASS_LOGBOOK_VALIDATE"
    };
    if !actor.offering_access(key, &class, &offering, Some(id)) {
        return Err(Error::Forbidden);
    }
    let entries = repo.progress(from_ref(id))?;
    if let Some(p) = proposal {
        let links = repo.chapter_links(from_ref(&offering.id))?;
        let valid = |key: &str| links.iter().any(|l| l.id == key);
        if p.target_id != *id
            || p.progress.iter().any(|i| !valid(&i.matter_id))
            || entries.iter().any(|e| !valid(&e.class_subject_matter_id))
            || (!p.progress.is_empty() || entries.iter().any(|e| e.completed.is_some()))
                && !actor.offering_access(key, &class, &offering, None)
        {
            return Err(Error::Forbidden);
        }
    }
    Ok(Target {
        lesson,
        class,
        offering,
        entries,
        state: repo.logbook_state(id)?,
    })
}
impl Target {
    pub fn official(&self) -> Proposal {
        Proposal::official(&self.lesson, &self.entries)
    }
    pub fn version(&self) -> u32 {
        self.state.as_ref().map_or(0, |s| s.version)
    }
    pub fn locked(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.locked)
    }
    pub fn apply(
        &self,
        repo: &impl Logbook,
        p: &Profile,
        proposal: &Proposal,
        now: Instant,
    ) -> Result<()> {
        let mut changed = vec![];
        for item in &proposal.progress {
            let previous = self
                .entries
                .iter()
                .find(|e| e.class_subject_matter_id == item.matter_id);
            let notes = item.notes.clone().unwrap_or_default();
            if previous.is_some_and(|e| e.completed == Some(item.completed) && e.notes == notes) {
                continue;
            }
            let mut entry = previous.cloned().unwrap_or_else(|| Entry {
                id: repo.generate_id(),
                lesson_session_id: self.lesson.id.clone(),
                class_subject_matter_id: item.matter_id.clone(),
                completed: None,
                notes: None,
                legacy_percentage: None,
                recorded_by_staff_id: Some(p.actor_id.clone()),
                recorded_at: now,
            });
            entry.completed = Some(item.completed);
            entry.notes = notes;
            repo.store_progress(&entry)?;
            changed.push(item.matter_id.clone());
        }
        for row in self.entries.iter().filter(|e| {
            e.completed.is_some()
                && !proposal
                    .progress
                    .iter()
                    .any(|i| i.matter_id == e.class_subject_matter_id)
        }) {
            repo.remove_progress(&row.id)?;
            changed.push(row.class_subject_matter_id.clone());
        }
        let mut lesson = self.lesson.clone();
        lesson.session_note = proposal.session_note.clone().filter(|n| !n.is_empty());
        repo.save_session(&lesson, None)?;
        if !changed.is_empty() {
            summarize(repo, self.offering.clone(), &changed)?;
        }
        Ok(())
    }
}
pub fn save(repo: &impl Logbook, actor: &Actor, mut cmd: Save, now: Instant) -> Result<State> {
    request_id(&mut cmd.request_id)?;
    cmd.proposal.clean()?;
    let p = actor.profile();
    let target = target(repo, actor, &cmd.proposal.target_id, Some(&cmd.proposal))?;
    if let Some(mut states) = repo.logbook_replay(p, Command::Save(&cmd))? {
        return states.pop().ok_or(Error::Storage);
    }
    if target.locked() {
        return Err(Error::Conflict(
            "CORRECTION_REQUIRED",
            "The logbook was validated; request a correction".into(),
        ));
    }
    if target.version() != cmd.expected_version {
        return Err(Error::Conflict(
            "CORRECTION_SOURCE_CHANGED",
            "The logbook changed".into(),
        ));
    }
    let before = target.official();
    let mut proposal = cmd.proposal.clone();
    proposal.normalize(&target.entries)?;
    target.apply(repo, p, &proposal, now)?;
    let state = State::next(
        target.state,
        p,
        now,
        target.lesson.id,
        Payload::Save { before, proposal },
        "saved",
        false,
    );
    repo.store_state(&state)?;
    repo.logbook_commit(p, Command::Save(&cmd), from_ref(&state))?;
    Ok(state)
}
pub fn validate(
    repo: &impl Logbook,
    actor: &Actor,
    mut cmd: Validate,
    now: Instant,
) -> Result<Vec<State>> {
    request_id(&mut cmd.request_id)?;
    let p = actor.profile();
    actor.require_staff(&p.school_id)?;
    if !(1..=100).contains(&cmd.lesson_session_ids.len()) {
        return Err(Error::Invalid("Select one to 100 lessons"));
    }
    let mut targets: Vec<Target> = vec![];
    for id in &cmd.lesson_session_ids {
        if !targets.iter().any(|t| t.lesson.id == *id) {
            targets.push(target(repo, actor, id, None)?);
        }
    }
    if let Some(states) = repo.logbook_replay(p, Command::Validate(&cmd))? {
        return Ok(states);
    }
    let mut states = vec![];
    for target in targets {
        if target.locked() {
            states.push(target.state.ok_or(Error::Storage)?);
            continue;
        }
        let snapshot = target.official();
        let state = State::next(
            target.state,
            p,
            now,
            target.lesson.id,
            Payload::Lock { snapshot },
            "validated",
            true,
        );
        repo.store_state(&state)?;
        states.push(state);
    }
    repo.logbook_commit(p, Command::Validate(&cmd), &states)?;
    Ok(states)
}
pub fn page(
    repo: &impl Logbook,
    session: &Session,
    q: &PageQuery,
    before: Option<(Instant, LessonId)>,
) -> Result<Vec<Summary>> {
    if !matches!(q.view.as_str(), "recorded" | "all") {
        return Err(Error::Invalid("Invalid logbook view"));
    }
    let actor = &session.actor;
    let teaching = session.teaching.as_ref().ok_or(Error::Forbidden)?;
    if !teaching.offerings.contains(&q.class_subject_id)
        || !repo
            .teacher_offerings(from_ref(&q.class_subject_id))?
            .iter()
            .any(|s| {
                s.offering == q.class_subject_id
                    && s.class == q.class_group_id
                    && actor.year() == Some(&s.year)
            })
    {
        return Err(Error::Forbidden);
    }
    repo.summary_page(&actor.profile().school_id, q, before)
}

pub struct Curriculum {
    pub links: Vec<ChapterLink>,
    pub matters: Vec<Matter>,
    pub lessons: Vec<LessonSession>,
    pub entries: Vec<Entry>,
}
pub(crate) fn curriculum(
    repo: &impl Logbook,
    program: &Program,
    lessons: Vec<LessonSession>,
) -> Result<Curriculum> {
    let links = repo.chapter_links(
        &program
            .offerings
            .iter()
            .map(|o| o.id.clone())
            .collect::<Vec<_>>(),
    )?;
    let mut matters = repo.matters(
        &program
            .subjects
            .iter()
            .map(|s| s.id.clone())
            .collect::<Vec<_>>(),
    )?;
    matters.retain(|m| links.iter().any(|l| l.subject_matter_id == m.id));
    let mut entries = repo.progress(&lessons.iter().map(|s| s.id.clone()).collect::<Vec<_>>())?;
    entries.retain(|e| {
        links.iter().any(|l| {
            l.id == e.class_subject_matter_id
                && lessons.iter().any(|s| {
                    s.id == e.lesson_session_id && s.class_subject_id == l.class_subject_id
                })
        })
    });
    Ok(Curriculum {
        links,
        matters,
        lessons,
        entries,
    })
}
pub fn guardian(repo: &impl Logbook, actor: &Actor, q: Child, now: Instant) -> Result<Curriculum> {
    actor.require_child(&q.student_id)?;
    if actor.year() != Some(&q.academic_year_id)
        || !repo
            .relationship(&actor.profile().actor_id, &q.student_id)?
            .is_some_and(|r| r.school_id == actor.profile().school_id)
    {
        return Err(Error::Forbidden);
    }
    if !matches!(q.view.as_str(), "progress" | "logbook") {
        return Err(Error::Invalid("Invalid curriculum view"));
    }
    let mut program = repo.program(Some(&q.academic_year_id))?;
    program.offerings.retain(|o| o.id == q.class_subject_id);
    let offering = program.offerings.first().ok_or(Error::Forbidden)?;
    program.subjects.retain(|s| {
        s.id == offering.subject_id
            && s.school_id == actor.profile().school_id
            && s.academic_year_id == q.academic_year_id
    });
    if program.subjects.is_empty() {
        return Err(Error::Forbidden);
    }
    let mut windows = vec![];
    for e in repo.history(&q.student_id)?.into_iter().filter(|e| {
        e.student_id == q.student_id
            && e.academic_year_id == q.academic_year_id
            && e.class_group_id == offering.class_group_id
    }) {
        for choice in repo.selections(&e.id)?.into_iter().filter(|c| {
            c.class_subject_id == q.class_subject_id && c.student_class_enrollment_id == e.id
        }) {
            windows.push((e.enrolled_at, e.ended_at(), choice))
        }
    }
    let included = |at: Instant| {
        windows.iter().any(|(start, end, choice)| {
            *start <= at && end.is_none_or(|e| at < e) && choice.effective_at(at)
        })
    };
    if !included(now) {
        return Err(Error::Forbidden);
    }
    let lessons = if q.view == "logbook" {
        repo.sessions(&scope(vec![q.class_subject_id.clone()]), None)?
            .into_iter()
            .filter(|l| {
                l.class_subject_id == q.class_subject_id
                    && l.school_id == actor.profile().school_id
                    && l.class_group_id == offering.class_group_id
                    && included(l.starts_at)
            })
            .collect()
    } else {
        vec![]
    };
    curriculum(repo, &program, lessons)
}
pub fn chapters(repo: &impl Logbook, session: &Session) -> Result<Vec<Matter>> {
    let program = crate::teaching::catalog_program(repo, session)?;
    repo.matters(
        &program
            .subjects
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
    )
}
pub fn links(repo: &impl Logbook, session: &Session) -> Result<Vec<ChapterLink>> {
    let program = crate::teaching::catalog_program(repo, session)?;
    repo.chapter_links(
        &program
            .offerings
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
    )
}
fn visible(repo: &impl Logbook, session: &Session) -> Result<Program> {
    let mut program = crate::teaching::program(repo, session)?;
    let classes = repo.classes()?;
    program.offerings.retain(|o| {
        classes.iter().any(|c| {
            o.class_group_id == c.id
                && [
                    "CLASS_LOGBOOK_READ",
                    "CLASS_LOGBOOK_MANAGE",
                    "CLASS_LOGBOOK_VALIDATE",
                ]
                .iter()
                .any(|key| session.actor.offering_access(key, c, o, None))
        })
    });
    program
        .subjects
        .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    Ok(program)
}
pub fn progress(repo: &impl Logbook, session: &Session) -> Result<Vec<Entry>> {
    if session.actor.profile().kind == Kind::Guardian {
        let program = crate::teaching::catalog_program(repo, session)?;
        let lessons = crate::calendar::lessons(repo, session)?;
        return Ok(curriculum(repo, &program, lessons)?.entries);
    }
    let program = visible(repo, session)?;
    let lessons = repo.sessions(
        &scope(program.offerings.iter().map(|o| o.id.clone()).collect()),
        None,
    )?;
    Ok(curriculum(repo, &program, lessons)?.entries)
}
pub struct Instructors {
    pub staff: Vec<catalog::StaffMember>,
    pub teachers: Vec<teaching::Teacher>,
    pub teacher_assignments: Vec<teaching::Assignment>,
    pub staff_assignments: Vec<staff::Assignment>,
}
pub struct Book {
    pub program: Program,
    pub instructors: Instructors,
    pub curriculum: Curriculum,
}
pub fn instructors(
    repo: &impl Logbook,
    actor: &Actor,
    offerings: &[OfferingId],
) -> Result<Instructors> {
    actor.require_staff(&actor.profile().school_id)?;
    let mut teacher_assignments = repo.assignments(None, actor.year())?;
    teacher_assignments.retain(|a|matches!(&a.teaching,Teaching::Subject{class_subject_id} if offerings.contains(class_subject_id)));
    let mut staff_assignments = repo.responsibilities(None, actor.year())?;
    staff_assignments.retain(|a| {
        a.class_subject_id
            .as_ref()
            .is_some_and(|id| offerings.contains(id))
    });
    let mut teachers = repo.teachers(None)?;
    teachers.retain(|t| {
        t.school_id == actor.profile().school_id
            && teacher_assignments.iter().any(|a| a.teacher_id == t.id)
    });
    let mut staff = repo.members()?;
    staff.retain(|s| {
        s.school_id == actor.profile().school_id
            && staff_assignments.iter().any(|a| a.staff_id == s.id)
    });
    Ok(Instructors {
        teacher_assignments,
        teachers,
        staff_assignments,
        staff,
    })
}
pub fn book(repo: &impl Logbook, session: &Session, query: Group) -> Result<Book> {
    let actor = &session.actor;
    actor.require_staff(&actor.profile().school_id)?;
    let mut program = visible(repo, session)?;
    program.offerings.retain(|o| {
        o.class_group_id == query.class_group_id
            && query.class_subject_id.as_ref().is_none_or(|id| *id == o.id)
    });
    program
        .subjects
        .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    let ids = program
        .offerings
        .iter()
        .map(|o| o.id.clone())
        .collect::<Vec<_>>();
    let instructors = instructors(repo, actor, &ids)?;
    let lessons = repo
        .sessions(&scope(ids), None)?
        .into_iter()
        .filter(|l| {
            l.class_group_id == query.class_group_id && l.school_id == actor.profile().school_id
        })
        .collect();
    let curriculum = curriculum(repo, &program, lessons)?;
    Ok(Book {
        program,
        curriculum,
        instructors,
    })
}
pub fn subject_labels(
    repo: &impl Logbook,
    session: &Session,
    ids: &[OfferingId],
) -> Result<Vec<(OfferingId, ClassId, String)>> {
    session
        .actor
        .require_staff(&session.actor.profile().school_id)?;
    let p = crate::teaching::program(repo, session)?;
    Ok(p.offerings
        .into_iter()
        .filter(|o| ids.contains(&o.id))
        .filter_map(|o| {
            Some((
                o.id,
                o.class_group_id,
                p.subjects
                    .iter()
                    .find(|s| s.id == o.subject_id)?
                    .name
                    .clone(),
            ))
        })
        .collect())
}
