use crate::{calendar::LessonScope, incidents::Incidents, logbook as books};
use edaya_authorization::Actor;
use edaya_domain::{
    attendance::{Mark, Record, Sheet},
    corrections::*,
    *,
};
use std::collections::BTreeMap;
#[derive(Clone, Copy)]
pub enum Command<'a> {
    Submit(&'a Request),
    Decide(Action, &'a Decide),
}
#[derive(Clone, Copy)]
pub enum MarkCommand<'a> {
    Arrival(&'a Checkpoint),
    Departure(&'a Checkpoint),
    Correct(&'a EditMark),
}
pub trait Corrections: Incidents {
    fn comment_record(&self, id: &str) -> Result<results::Report>;
    fn feedback(&self, id: &str, visible_only: bool) -> Result<Option<results::Report>>;
    fn feedback_history(&self, id: &str) -> Result<Vec<FeedbackEvent>>;
    fn visible_report(&self, mut report: results::Report) -> Result<results::Report> {
        if let Some(snapshot) = self.feedback(&report.id, true)? {
            report.apply_feedback(&snapshot)
        }
        Ok(report)
    }
    fn publication_pending(&self, id: &str) -> Result<bool>;
    fn request_replacement(
        &self,
        report: &results::Report,
        issuance: &str,
        now: Instant,
    ) -> Result<()>;

    fn correction(&self, id: &str) -> Result<Option<(Correction, Snapshot)>>;
    fn corrections_for(&self, workflow: &str, id: &str) -> Result<Vec<Correction>>;
    fn review_queue(&self, workflow: &str, classes: &[ClassId]) -> Result<Vec<Correction>>;
    fn save_correction(&self, row: &Correction, snapshot: &Snapshot) -> Result<()>;
    fn correction_receipt(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Correction>>;
    fn correction_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        row: &Correction,
        now: Instant,
    ) -> Result<()>;
    fn mark(&self, id: &str) -> Result<Record>;
    fn mark_history(&self, id: &str) -> Result<Vec<MarkEvent>>;
    fn update_mark(&self, mark: &Record, event: &MarkEvent, version: u32) -> Result<()>;
    fn mark_receipt(&self, p: &Profile, cmd: MarkCommand<'_>) -> Result<Option<MarkResult>>;
    fn mark_commit(
        &self,
        p: &Profile,
        cmd: MarkCommand<'_>,
        result: &MarkResult,
        now: Instant,
    ) -> Result<()>;
}

pub struct MarkSource {
    record: Record,
    sheet: Sheet,
    class: Class,
    history: Vec<MarkEvent>,
}
impl MarkSource {
    fn load(repo: &impl Corrections, actor: &Actor, id: &str, review: bool) -> Result<Self> {
        let record = repo.mark(id)?;
        let sheet = repo.sheet(&record.sheet_id)?.ok_or(Error::Forbidden)?;
        let class = repo.class(&sheet.class_group_id)?;
        if record.school_id != actor.profile().school_id
            || sheet.school_id != record.school_id
            || class.school_id != record.school_id
            || actor.year().is_some_and(|y| y != &class.academic_year_id)
        {
            return Err(Error::Forbidden);
        }
        if review {
            if !can_review(actor, &class, "attendance") {
                return Err(Error::Forbidden);
            }
        } else {
            let lesson = sheet
                .lesson_session_id
                .as_ref()
                .map(|l| repo.lesson(l))
                .transpose()?;
            actor.call_attendance(&class, lesson.as_ref())?;
        }
        let history = repo.mark_history(id)?;
        Ok(Self {
            record,
            sheet,
            class,
            history,
        })
    }
    fn payload(&self) -> MarkPayload {
        self.history
            .last()
            .map(|e| e.payload.clone())
            .unwrap_or_default()
    }
    fn window(&self, repo: &impl Corrections) -> Result<(Instant, Instant)> {
        if let Some(id) = &self.sheet.lesson_session_id {
            let l = repo
                .sessions(
                    &LessonScope {
                        lessons: vec![id.clone()],
                        subjects: vec![],
                        classes: vec![],
                    },
                    None,
                )?
                .pop()
                .filter(|l| {
                    l.class_group_id == self.class.id && l.school_id == self.class.school_id
                })
                .ok_or(Error::Forbidden)?;
            Ok((l.starts_at, l.ends_at))
        } else {
            Ok((
                self.sheet.date,
                self.sheet
                    .date
                    .checked_add_signed(chrono::Duration::days(1))
                    .ok_or(Error::Storage)?,
            ))
        }
    }
    fn apply(
        &mut self,
        repo: &impl Corrections,
        p: &Profile,
        action: &str,
        payload: MarkPayload,
        now: Instant,
    ) -> Result<u32> {
        let next = (self.history.len() as u32)
            .checked_add(1)
            .ok_or(Error::Storage)?;
        let event = MarkEvent {
            at: now,
            subject_id: p.subject_id.clone(),
            action: action.into(),
            payload,
        };
        repo.update_mark(&self.record, &event, next)?;
        Ok(next)
    }
}
pub(crate) fn can_review(actor: &Actor, class: &Class, workflow: &str) -> bool {
    let permission = match workflow {
        "report_comments" => "REPORT_CARD_REVIEW_COMMENTS",
        "logbook" => "CLASS_LOGBOOK_VALIDATE",
        "discipline" => "DISCIPLINE_VALIDATE",
        "attendance" => "ATTENDANCE_VALIDATE",
        _ => return false,
    };
    actor.profile().kind == Kind::Staff
        && actor.year().is_none_or(|y| *y == class.academic_year_id)
        && actor.class_access(permission, class)
}
fn can_publish(actor: &Actor, class: &Class, workflow: &str) -> bool {
    workflow == "report_comments"
        && actor.profile().kind == Kind::Staff
        && actor.year().is_none_or(|y| *y == class.academic_year_id)
        && actor.class_access("REPORT_CARD_PUBLISH", class)
}
fn can_read(actor: &Actor, class: &Class, workflow: &str) -> bool {
    can_review(actor, class, workflow) || can_publish(actor, class, workflow)
}
struct ReportSource {
    version: u32,
    class: Class,
    record: results::Report,
    before: ReportProposal,
}
enum Source {
    Report(Box<ReportSource>),
    Book(Box<books::Target>),
    Incident(Box<crate::incidents::Target>),
    Mark(Box<MarkSource>),
}
impl Source {
    fn load(
        repo: &impl Corrections,
        actor: &Actor,
        proposal: &Proposal,
        review: bool,
    ) -> Result<Self> {
        match proposal {
            Proposal::Report(p) => {
                let record = repo.visible_report(repo.comment_record(&p.target_id)?)?;
                let version = repo
                    .feedback(&p.target_id, false)?
                    .map_or(record.version, |snapshot| {
                        snapshot.version.max(record.version)
                    });
                let class = repo.class(&record.class_group_id)?;
                if class.school_id != actor.profile().school_id
                    || record.academic_year_id != class.academic_year_id
                    || actor.year().is_some_and(|y| *y != record.academic_year_id)
                {
                    return Err(Error::Forbidden);
                }
                let allow = |s: Option<&results::Section>| {
                    review || actor.report_comment(&class, &record.student_id, s)
                };
                if !review
                    && !actor.report_access("REPORT_CARD_COMMENT", &class, &record.student_id)
                {
                    return Err(Error::Forbidden);
                }
                let before = p.original(&record, allow)?;
                Ok(Self::Report(Box::new(ReportSource {
                    version,
                    record,
                    class,
                    before,
                })))
            }
            Proposal::Incident(p) => Ok(Self::Incident(Box::new(crate::incidents::Target::load(
                repo, actor, p, review,
            )?))),
            Proposal::Logbook(p) => Ok(Self::Book(Box::new(books::target(
                repo,
                actor,
                &p.target_id,
                (!review).then_some(p),
            )?))),
            Proposal::Attendance(p) => Ok(Self::Mark(Box::new(MarkSource::load(
                repo,
                actor,
                &p.target_id,
                review,
            )?))),
        }
    }
    fn class(&self) -> &Class {
        match self {
            Self::Report(t) => &t.class,
            Self::Book(t) => &t.class,
            Self::Incident(t) => &t.class,
            Self::Mark(t) => &t.class,
        }
    }
    fn students(&self) -> Vec<StudentId> {
        match self {
            Self::Report(t) => vec![t.record.student_id.clone()],
            Self::Book(_) => vec![],
            Self::Incident(t) => t.snapshot.official().student_ids,
            Self::Mark(t) => vec![t.record.entry.student_id.clone()],
        }
    }
    fn version(&self) -> u32 {
        match self {
            Self::Report(t) => t.version,
            Self::Book(t) => t.version(),
            Self::Incident(t) => t.state.version,
            Self::Mark(t) => t.history.len() as u32,
        }
    }
    fn locked(&self) -> bool {
        match self {
            Self::Report(t) => t.record.published(),
            Self::Book(t) => t.locked(),
            Self::Incident(t) => t.locked(),
            Self::Mark(_) => true,
        }
    }
    fn normalize(&self, p: &mut Proposal) -> Result<()> {
        if let (Self::Book(t), Proposal::Logbook(p)) = (self, p) {
            p.normalize(&t.entries)?
        }
        Ok(())
    }
    fn consequences(&self, p: &Proposal) -> Vec<String> {
        if matches!(self, Self::Report(_)) {
            return vec!["replace_published_report".into()];
        }
        if let Self::Incident(t) = self
            && t.snapshot.has_outcomes()
        {
            return vec!["review_discipline_outcomes".into()];
        }
        if let (Self::Mark(t), Proposal::Attendance(p)) = (self, p)
            && t.record.justification_status != "none"
            && t.record.entry.status != p.status
        {
            return vec!["supersede_attendance_justification".into()];
        }
        vec![]
    }
    fn official(&self) -> Proposal {
        match self {
            Self::Report(t) => Proposal::Report(t.before.clone()),
            Self::Book(t) => Proposal::Logbook(t.official()),
            Self::Incident(t) => Proposal::Incident(t.snapshot.official()),
            Self::Mark(t) => Proposal::Attendance(AttendanceProposal {
                workflow: "attendance".into(),
                target_id: t.record.id.clone(),
                status: t.record.entry.status,
                notes: t.record.entry.notes.clone(),
                teacher_explanation: t.payload().teacher_explanation,
            }),
        }
    }
    fn snapshot(&self) -> Snapshot {
        match self {
            Self::Report(t) => Snapshot::Report(Box::new(t.record.clone())),
            Self::Book(t) => Snapshot::Book(t.official()),
            Self::Incident(t) => Snapshot::Incident(Box::new(t.snapshot.clone())),
            Self::Mark(t) => Snapshot::Mark(Box::new(t.record.clone())),
        }
    }
    fn apply(
        self,
        repo: &impl Corrections,
        actor: &Actor,
        proposal: &Proposal,
        now: Instant,
    ) -> Result<()> {
        let p = actor.profile();
        match (self, proposal) {
            (Self::Incident(t), Proposal::Incident(next)) => {
                t.apply(repo, p, next, now).map(|_| ())
            }
            (Self::Book(t), Proposal::Logbook(next)) => {
                let links = repo.chapter_links(std::slice::from_ref(&t.offering.id))?;
                if next
                    .progress
                    .iter()
                    .any(|item| !links.iter().any(|l| l.id == item.matter_id))
                {
                    return Err(Error::Forbidden);
                }
                let before = t.official();
                t.apply(repo, p, next, now)?;
                let state = logbook::State::next(
                    t.state,
                    p,
                    now,
                    t.lesson.id,
                    logbook::Payload::Save {
                        before,
                        proposal: next.clone(),
                    },
                    "correction_approved",
                    true,
                );
                repo.store_state(&state)
            }
            (Self::Mark(mut t), Proposal::Attendance(next)) => {
                let payload = MarkPayload {
                    before: Some(t.record.clone()),
                    proposal: Some(next.clone()),
                    teacher_explanation: next.teacher_explanation.clone(),
                    ..Default::default()
                };
                t.record
                    .correct(next.status, next.notes.clone(), &p.actor_id, now);
                t.apply(repo, p, "correction_approved", payload, now)?;
                Ok(())
            }
            _ => Err(Error::Forbidden),
        }
    }
}
fn load(repo: &impl Corrections, p: &Profile, id: &str) -> Result<(Correction, Snapshot)> {
    repo.correction(id)?
        .filter(|(r, _)| {
            r.school_id == p.school_id
                && r.workflow == r.proposal.workflow()
                && r.target_id == r.proposal.id()
        })
        .ok_or(Error::Forbidden)
}
fn unchanged() -> Error {
    Error::Conflict(
        "CORRECTION_UNCHANGED",
        "The proposed values are unchanged".into(),
    )
}
fn pending(repo: &impl Corrections, workflow: &str, id: &str) -> Result<bool> {
    Ok(repo.corrections_for(workflow, id)?.iter().any(|row| {
        matches!(
            row.status.as_str(),
            "pending" | "approved_pending_publication"
        )
    }))
}
pub fn submit(
    repo: &impl Corrections,
    actor: &Actor,
    mut cmd: Request,
    revise: bool,
    now: Instant,
) -> Result<Correction> {
    cmd.clean(revise)?;
    let p = actor.profile();
    let previous = if let Some(id) = &cmd.correction_id {
        let (row, _) = load(repo, p, id)?;
        if row.author_subject_id != p.subject_id
            || row.target_id != cmd.proposal.id()
            || row.workflow != cmd.proposal.workflow()
        {
            return Err(Error::Forbidden);
        }
        Some(row)
    } else {
        None
    };
    let source = Source::load(repo, actor, &cmd.proposal, false)?;
    let key = Command::Submit(&cmd);
    if let Some(saved) = repo.correction_receipt(p, key)? {
        return Ok(saved);
    }
    let mut proposal = cmd.proposal.clone();
    source.normalize(&mut proposal)?;
    let before = source.official();
    let row = if let Some(mut row) = previous {
        if row.workflow == "report_comments"
            && matches!(
                row.status.as_str(),
                "pending" | "approved_pending_publication"
            )
            && row.version == cmd.expected_version
        {
            row.base_version = source.version();
        } else {
            row.pending(cmd.expected_version)?;
        }
        if row.workflow != "report_comments"
            && (row.base_version != source.version() || row.before != before)
        {
            return Err(Error::Conflict(
                "CORRECTION_SOURCE_CHANGED",
                "The official record changed".into(),
            ));
        }
        if before == proposal {
            return Err(unchanged());
        }
        row.revise(proposal, cmd.reason.clone(), now)?;
        row.before = before;
        row
    } else {
        if matches!(&source, Source::Report(_)) && repo.publication_pending(proposal.id())? {
            return Err(assessments::conflict(
                "REPORT_REVISION_PENDING",
                "Wait for the revised report document before requesting another correction",
            ));
        }
        if !source.locked() {
            return Err(Error::Conflict(
                "CORRECTION_NOT_REQUIRED",
                "Save this entry directly until it is submitted or validated".into(),
            ));
        }
        if source.version() != cmd.expected_version {
            return Err(Error::Conflict(
                "CORRECTION_SOURCE_CHANGED",
                "The record changed; reload before requesting a correction".into(),
            ));
        }
        if before == proposal {
            return Err(unchanged());
        }
        if pending(repo, proposal.workflow(), proposal.id())? {
            return Err(Error::Conflict(
                "CORRECTION_PENDING",
                "Revise or withdraw the existing pending request".into(),
            ));
        }
        Correction {
            period_id: match &source {
                Source::Report(t) => Some(t.record.period_id.clone()),
                _ => None,
            },
            document_issuance_id: None,
            id: repo.generate_id(),
            school_id: p.school_id.clone(),
            workflow: proposal.workflow().into(),
            target_id: proposal.id().into(),
            class_group_id: source.class().id.clone(),
            student_ids: source.students(),
            status: "pending".into(),
            version: 0,
            base_version: source.version(),
            author_subject_id: p.subject_id.clone(),
            reason: cmd.reason.clone(),
            consequences: source.consequences(&proposal),
            before,
            proposal,
            created_at: now,
            decided_at: None,
            decided_by: None,
            rejection_reason: None,
            revisions: vec![],
        }
    };
    repo.save_correction(&row, &source.snapshot())?;
    repo.correction_commit(p, key, &row, now)?;
    Ok(row)
}
pub fn decide(
    repo: &impl crate::documents::Documents,
    actor: &Actor,
    mut cmd: Decide,
    action: Action,
    now: Instant,
) -> Result<Correction> {
    cmd.clean(action)?;
    let p = actor.profile();
    let (mut row, snapshot) = load(repo, p, &cmd.correction_id)?;
    let author = p.subject_id == row.author_subject_id;
    if action == Action::Withdraw {
        if !author {
            return Err(Error::Forbidden);
        }
        Source::load(repo, actor, &row.proposal, false)?;
    } else if action == Action::Publish {
        if !can_publish(actor, &repo.class(&row.class_group_id)?, &row.workflow) {
            return Err(Error::Forbidden);
        }
    } else if author || !can_review(actor, &repo.class(&row.class_group_id)?, &row.workflow) {
        return Err(Error::Forbidden);
    }
    let key = Command::Decide(action, &cmd);
    if let Some(saved) = repo.correction_receipt(p, key)? {
        return Ok(saved);
    }
    let waiting = row.status == "approved_pending_publication";
    if row.version != cmd.expected_version
        || match action {
            Action::Publish => !waiting,
            Action::Approve => row.status != "pending",
            _ => row.status != "pending" && !waiting,
        }
    {
        return Err(assessments::conflict(
            "CORRECTION_VERSION_CONFLICT",
            "The correction changed; reload it",
        ));
    }
    if matches!(action, Action::Approve | Action::Publish) {
        let source = Source::load(repo, actor, &row.proposal, true)?;
        if source.version() != row.base_version
            || source.official() != row.before
            || source.snapshot() != snapshot
            || source.class().id != row.class_group_id
        {
            return Err(Error::Conflict(
                "CORRECTION_SOURCE_CHANGED",
                "The official record or staff decision changed; request a fresh correction".into(),
            ));
        }
        if row.workflow == "logbook" && row.proposal == row.before {
            return Err(unchanged());
        }
        if row
            .consequences
            .iter()
            .any(|c| c != "review_discipline_outcomes")
            && action != Action::Publish
            && !cmd.confirm_consequences
        {
            return Err(Error::Conflict(
                "CORRECTION_CONFIRM_CONSEQUENCES",
                "Confirm the displayed justification or document consequence".into(),
            ));
        }
        if let (Source::Report(target), Proposal::Report(change)) = (&source, &row.proposal) {
            if action == Action::Publish {
                let mut record = target.record.clone();
                record.version = target.version;
                change.replace(&mut record)?;
                let issuance = repo.generate_id();
                repo.request_replacement(&record, &issuance, now)?;
                crate::documents::queue_report(repo, p, &record, Some(issuance.clone()), now)?;
                row.document_issuance_id = Some(issuance)
            }
        } else {
            source.apply(repo, actor, &row.proposal, now)?;
        }
    }
    row.decide(action, p.subject_id.clone(), cmd.reason.clone(), now)?;
    repo.save_correction(&row, &snapshot)?;
    repo.correction_commit(p, key, &row, now)?;
    Ok(row)
}
pub enum Receipt {
    Logbook(logbook::Save),
    Correction(Request, bool),
}
pub struct Context {
    pub teacher: String,
    pub class_name: String,
    pub students: Vec<(StudentId, String)>,
}
struct Names {
    teachers: BTreeMap<String, String>,
    students: BTreeMap<String, String>,
}
impl Names {
    fn load(repo: &impl Corrections, school: &SchoolId, students: &[StudentId]) -> Result<Self> {
        let mut t = BTreeMap::new();
        for member in repo
            .members()?
            .into_iter()
            .filter(|s| s.school_id == *school)
        {
            if let Some(id) = member.subject_id {
                t.insert(
                    id.to_string(),
                    format!("{} {}", member.first_name, member.last_name),
                );
            }
        }
        for teacher in repo
            .teachers(None)?
            .into_iter()
            .filter(|s| s.school_id == *school)
        {
            if let Some(id) = teacher.subject_id {
                t.insert(
                    id.to_string(),
                    format!("{} {}", teacher.first_name, teacher.last_name),
                );
            }
        }
        let students = repo
            .students(students)?
            .into_iter()
            .filter(|s| s.school_id == *school)
            .map(|s| {
                (
                    s.id.to_string(),
                    format!("{} {}", s.first_name, s.last_name),
                )
            })
            .collect();
        Ok(Self {
            teachers: t,
            students,
        })
    }
    fn context(&self, author: &SubjectId, class: &Class, students: &[StudentId]) -> Context {
        Context {
            class_name: class.name.clone(),
            teacher: self
                .teachers
                .get(author.as_str())
                .cloned()
                .unwrap_or_default(),
            students: students
                .iter()
                .filter_map(|id| Some((id.clone(), self.students.get(id.as_str())?.clone())))
                .collect(),
        }
    }
}
pub enum Events {
    Report(Vec<FeedbackEvent>),
    Book(Vec<logbook::History>),
    Attendance(Vec<MarkEvent>),
    Incident(Vec<incidents::Event>),
}
pub struct Eligibility {
    pub context: Context,
    pub version: u32,
    pub locked: bool,
    pub official: Proposal,
    pub delivered: Option<bool>,
    pub historical: Option<Vec<logbook::Entry>>,
    pub history: Events,
    pub corrections: Vec<Correction>,
    pub consequences: Vec<String>,
}
pub fn eligibility(
    repo: &impl Corrections,
    actor: &Actor,
    mut input: Proposal,
    legacy: Option<Receipt>,
) -> Result<Eligibility> {
    input.clean()?;
    let source = Source::load(repo, actor, &input, false)?;
    let p = actor.profile();
    let delivered = match legacy {
        None => None,
        Some(Receipt::Logbook(mut cmd))
            if input.workflow() == "logbook" && cmd.proposal.target_id.as_str() == input.id() =>
        {
            request_id(&mut cmd.request_id)?;
            cmd.proposal.clean()?;
            Some(
                repo.logbook_replay(p, books::Command::Save(&cmd))?
                    .is_some(),
            )
        }
        Some(Receipt::Correction(mut cmd, revise))
            if input.workflow() == "logbook"
                && cmd.proposal.workflow() == "logbook"
                && cmd.proposal.id() == input.id() =>
        {
            cmd.clean(revise)?;
            Some(repo.correction_receipt(p, Command::Submit(&cmd))?.is_some())
        }
        _ => return Err(Error::Forbidden),
    };
    let students = source.students();
    let context = Names::load(repo, &p.school_id, &students)?.context(
        &p.subject_id,
        source.class(),
        &students,
    );
    let mut corrections = repo.corrections_for(input.workflow(), input.id())?;
    if input.workflow() == "report_comments" && p.kind == Kind::Teacher {
        corrections.retain(|r| {
            r.author_subject_id == p.subject_id
                && matches!(
                    r.status.as_str(),
                    "pending" | "approved_pending_publication"
                )
                && Source::load(repo, actor, &r.proposal, false).is_ok()
        });
        for r in &mut corrections {
            r.revisions.clear()
        }
    }
    let version = source.version();
    let locked = source.locked();
    let official = source.official();
    let consequences = source.consequences(&input);
    let (historical, history) = match source {
        Source::Book(t) => (
            Some(
                t.entries
                    .into_iter()
                    .filter(|e| e.completed.is_none())
                    .collect(),
            ),
            Events::Book(t.state.map(|s| s.history).unwrap_or_default()),
        ),
        Source::Report(_) => (None, Events::Attendance(vec![])),
        Source::Mark(t) => (None, Events::Attendance(t.history)),
        Source::Incident(t) => (None, Events::Incident(t.state.history)),
    };
    Ok(Eligibility {
        context,
        corrections,
        version,
        locked,
        official,
        consequences,
        delivered,
        historical,
        history,
    })
}
pub struct Detail {
    pub document: Option<documents::Projection>,
    pub context: Context,
    pub row: Correction,
    pub history: Events,
    pub snapshot: Snapshot,
    pub fields: BTreeMap<String, String>,
    pub review: bool,
    pub reject: bool,
    pub publish: bool,
    pub hide_snapshot: bool,
    pub withdraw: bool,
}
pub fn detail(repo: &impl crate::documents::Documents, actor: &Actor, id: &str) -> Result<Detail> {
    let p = actor.profile();
    let (mut row, snapshot) = load(repo, p, id)?;
    let hide_snapshot = p.kind == Kind::Teacher && row.workflow == "report_comments";
    if hide_snapshot {
        if row.author_subject_id != p.subject_id
            || !matches!(
                row.status.as_str(),
                "pending" | "approved_pending_publication"
            )
        {
            return Err(Error::Forbidden);
        }
        row.revisions.clear()
    }
    let class = repo.class(&row.class_group_id)?;
    let author = row.author_subject_id == p.subject_id;
    if author {
        Source::load(repo, actor, &row.proposal, false)?;
    } else if !can_read(actor, &class, &row.workflow) {
        return Err(Error::Forbidden);
    }
    let mut ids = row.student_ids.clone();
    if let Proposal::Incident(proposal) = &row.proposal {
        for id in &proposal.student_ids {
            if !ids.contains(id) {
                ids.push(id.clone())
            }
        }
    }
    let context =
        Names::load(repo, &p.school_id, &ids)?.context(&row.author_subject_id, &class, &ids);
    let document = if hide_snapshot {
        None
    } else if let Some(id) = &row.document_issuance_id {
        repo.packet(id)?.map(|v| v.projection)
    } else {
        None
    };
    let mut fields = BTreeMap::new();
    let history = match (&row.before, &row.proposal) {
        (Proposal::Report(_), Proposal::Report(_)) => {
            let report = repo.comment_record(&row.target_id)?;
            for s in results::Section::flat(&report.section_results) {
                fields.insert(s.section_id.clone(), s.name.clone());
            }
            row.document_issuance_id = None;
            Events::Report(if hide_snapshot {
                vec![]
            } else {
                repo.feedback_history(&row.target_id)?
            })
        }
        (Proposal::Incident(_), Proposal::Incident(_)) => Events::Incident(
            repo.incident_state(&row.target_id)?
                .map(|s| s.history)
                .unwrap_or_default(),
        ),
        (Proposal::Logbook(old), Proposal::Logbook(new)) => {
            for item in old.progress.iter().chain(&new.progress) {
                if let Some(link) = repo.chapter_link(&item.matter_id)?
                    && let Some(chapter) = repo.chapter(&link.subject_matter_id)?
                {
                    fields.insert(item.matter_id.clone(), chapter.name);
                }
            }
            Events::Book(
                repo.logbook_state(&old.target_id)?
                    .map(|s| s.history)
                    .unwrap_or_default(),
            )
        }
        (Proposal::Attendance(_), Proposal::Attendance(_)) => {
            Events::Attendance(repo.mark_history(&row.target_id)?)
        }
        _ => return Err(Error::Storage),
    };
    let active = row.status == "pending";
    let waiting = row.status == "approved_pending_publication";
    let review = !author && can_review(actor, &class, &row.workflow);
    Ok(Detail {
        document,
        hide_snapshot,
        publish: waiting && can_publish(actor, &class, &row.workflow),
        reject: (active || waiting) && review,
        context,
        row,
        snapshot,
        fields,
        history,
        review: active && review,
        withdraw: (active || waiting) && author,
    })
}
#[derive(Default)]
pub struct Queue {
    pub items: Vec<(Correction, Context)>,
    pub classes: BTreeMap<String, String>,
    pub teachers: BTreeMap<String, String>,
    pub students: BTreeMap<String, String>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
}
pub fn list(repo: &impl Corrections, actor: &Actor, q: Search) -> Result<Queue> {
    let school = &actor.profile().school_id;
    actor.require_staff(school)?;
    let classes = repo.classes()?;
    let mut rows = vec![];
    let mut queue = Queue {
        offset: q.offset.unwrap_or(0),
        limit: q.limit.unwrap_or(25),
        ..Default::default()
    };
    let status = q.status.as_deref().unwrap_or("pending");
    if !matches!(
        status,
        "pending"
            | "approved"
            | "rejected"
            | "withdrawn"
            | "approved_pending_publication"
            | "published"
    ) || q.workflow.as_deref().is_some_and(|w| {
        !matches!(
            w,
            "attendance" | "grades" | "logbook" | "discipline" | "report_comments"
        )
    }) || !(1..=100).contains(&queue.limit)
    {
        return Err(Error::Invalid("Invalid correction filters"));
    }
    for workflow in ["attendance", "logbook", "discipline", "report_comments"] {
        if q.workflow.as_ref().is_some_and(|s| s != workflow) {
            continue;
        }
        let ids = classes
            .iter()
            .filter(|c| can_read(actor, c, workflow))
            .map(|c| c.id.clone())
            .collect::<Vec<_>>();
        rows.extend(repo.review_queue(workflow, &ids)?.into_iter().map(|mut r| {
            r.document_issuance_id = None;
            r
        }))
    }
    rows.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    let students = rows
        .iter()
        .flat_map(|r| r.student_ids.iter().cloned())
        .collect::<Vec<_>>();
    let labels = Names::load(repo, school, &students)?;
    let search = q.search.unwrap_or_default().to_lowercase();
    for row in rows {
        let class = classes
            .iter()
            .find(|c| c.id == row.class_group_id && can_read(actor, c, &row.workflow))
            .ok_or(Error::Forbidden)?;
        let context = labels.context(&row.author_subject_id, class, &row.student_ids);
        queue
            .classes
            .insert(row.class_group_id.to_string(), context.class_name.clone());
        queue
            .teachers
            .insert(row.author_subject_id.to_string(), context.teacher.clone());
        for (id, name) in &context.students {
            queue.students.insert(id.to_string(), name.clone());
        }
        if row.status != status
            || q.period_id
                .as_ref()
                .is_some_and(|period| Some(period) != row.period_id.as_ref())
            || q.class_group_id
                .as_ref()
                .is_some_and(|id| *id != row.class_group_id)
            || q.teacher_subject_id
                .as_ref()
                .is_some_and(|id| *id != row.author_subject_id)
            || q.student_id
                .as_ref()
                .is_some_and(|id| !row.student_ids.contains(id))
            || q.from.is_some_and(|at| row.created_at < at)
            || q.to.is_some_and(|at| row.created_at > at)
        {
            continue;
        }
        if !search.is_empty()
            && ![&row.reason, &context.class_name, &context.teacher]
                .into_iter()
                .chain(context.students.iter().map(|(_, name)| name))
                .any(|value| value.to_lowercase().contains(&search))
        {
            continue;
        }
        if queue.total >= queue.offset && queue.items.len() < queue.limit {
            queue.items.push((row, context));
        }
        queue.total += 1;
    }
    Ok(queue)
}
pub fn personal_request(
    repo: &impl Corrections,
    actor: &Actor,
    record: &Record,
) -> Result<Option<Correction>> {
    if actor.profile().school_id != record.school_id {
        return Err(Error::Forbidden);
    }
    Ok(repo
        .corrections_for("attendance", &record.id)?
        .into_iter()
        .find(|r| r.status == "pending" && r.author_subject_id == actor.profile().subject_id))
}
fn check_version(source: &MarkSource, version: u32) -> Result<()> {
    if version as usize != source.history.len() {
        return Err(Error::Conflict(
            "ATTENDANCE_VERSION_CONFLICT",
            "The attendance record changed".into(),
        ));
    }
    Ok(())
}
pub fn correct(
    repo: &impl Corrections,
    actor: &Actor,
    mut cmd: EditMark,
    now: Instant,
) -> Result<MarkResult> {
    cmd.clean()?;
    let mut source = MarkSource::load(repo, actor, &cmd.record_id, true)?;
    let key = MarkCommand::Correct(&cmd);
    let p = actor.profile();
    if let Some(saved) = repo.mark_receipt(p, key)? {
        return Ok(saved);
    }
    check_version(&source, cmd.expected_version)?;
    if pending(repo, "attendance", &cmd.record_id)? {
        return Err(Error::Conflict(
            "CORRECTION_PENDING",
            "Approve or reject the pending correction request first".into(),
        ));
    }
    let notes = cmd
        .notes
        .clone()
        .unwrap_or_else(|| source.record.entry.notes.clone());
    if source.record.entry.status == cmd.status && source.record.entry.notes == notes {
        return Err(unchanged());
    }
    let mut payload = source.payload();
    payload.before = Some(source.record.clone());
    payload.reason = Some(cmd.reason.clone().flatten());
    source.record.correct(cmd.status, notes, &p.actor_id, now);
    let version = source.apply(repo, p, "staff_corrected", payload, now)?;
    let result = MarkResult {
        version,
        record: Some(source.record),
        departed_at: None,
    };
    repo.mark_commit(p, key, &result, now)?;
    Ok(result)
}
pub fn checkpoint(
    repo: &impl Corrections,
    actor: &Actor,
    mut cmd: Checkpoint,
    arrival: bool,
    now: Instant,
) -> Result<MarkResult> {
    request_id(&mut cmd.request_id)?;
    let mut source = MarkSource::load(repo, actor, &cmd.record_id, false)?;
    let key = if arrival {
        MarkCommand::Arrival(&cmd)
    } else {
        MarkCommand::Departure(&cmd)
    };
    let p = actor.profile();
    if let Some(saved) = repo.mark_receipt(p, key)? {
        return Ok(saved);
    }
    check_version(&source, cmd.expected_version)?;
    let (start, end) = source.window(repo)?;
    let valid = cmd.occurred_at >= start && cmd.occurred_at <= now && now <= end;
    let mut payload = source.payload();
    let result = if arrival {
        if !valid {
            return Err(Error::Conflict(
                "ATTENDANCE_ARRIVAL_REVIEW_REQUIRED",
                "This arrival is outside the active attendance window; request a correction".into(),
            ));
        }
        if source.record.entry.status != Mark::Absent {
            return Err(Error::Conflict(
                "ATTENDANCE_ARRIVAL_NOT_APPLICABLE",
                "An arrival can be appended only to a recorded absence".into(),
            ));
        }
        payload.occurred_at = Some(cmd.occurred_at);
        payload.previous = Some(source.record.clone());
        source.record.entry.status = Mark::Late;
        source.record.updated_at = now;
        let version = source.apply(repo, p, "arrival", payload, now)?;
        MarkResult {
            version,
            record: Some(source.record),
            departed_at: None,
        }
    } else {
        if source.record.entry.status == Mark::Absent
            || source.history.iter().any(|h| h.action == "departure")
        {
            return Err(Error::Conflict(
                "ATTENDANCE_DEPARTURE_NOT_APPLICABLE",
                "Record one departure for a pupil who is present or late".into(),
            ));
        }
        let last = source
            .history
            .iter()
            .rev()
            .find(|h| h.action == "arrival")
            .and_then(|h| h.payload.occurred_at);
        if !valid || last.is_some_and(|at| cmd.occurred_at < at) {
            return Err(Error::Conflict(
                "ATTENDANCE_DEPARTURE_OUTSIDE_WINDOW",
                "Record the departure during this register, after arrival".into(),
            ));
        }
        payload.departed_at = Some(cmd.occurred_at);
        let version = source.apply(repo, p, "departure", payload, now)?;
        MarkResult {
            version,
            record: None,
            departed_at: Some(cmd.occurred_at),
        }
    };
    repo.mark_commit(p, key, &result, now)?;
    Ok(result)
}
