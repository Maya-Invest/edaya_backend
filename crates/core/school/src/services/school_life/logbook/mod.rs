use crate::domain::access::authorization::Actor;
use crate::domain::{
    academics::teaching::{ClassSubject, Program, Teaching},
    school_life::logbook::*,
    timetable::calendar::LessonSession,
    *,
};
use crate::ports::school_life::{Logbook, LogbookCommand as Command};
use crate::{ports::timetable::LessonScope, services::Session};
use std::slice::from_ref;

mod queries;

pub(crate) use queries::curriculum;
pub use queries::{
    Book, Curriculum, Instructors, book, chapters, guardian, instructors, links, page, progress,
    subject_labels,
};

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
