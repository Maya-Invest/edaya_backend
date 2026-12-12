use crate::{calendar::Calendar, people::Registry};
use edaya_authorization::Actor;
use edaya_domain::{
    assessments::*,
    catalog::GradingPolicy,
    teaching::{ClassSubject, Program},
    *,
};
use std::collections::{BTreeMap, HashSet};
const WRITE: &str = "ASSESSMENT_MANAGE";
const EDIT: &str = "GRADE_MANAGE";
const READ: &str = "GRADE_READ";
const VALIDATE: &str = "GRADE_VALIDATE";
const VISIBLE: &[&str] = &[
    "ASSESSMENT_READ",
    READ,
    "CLASS_LOGBOOK_READ",
    EDIT,
    "TIMETABLE_READ",
    "ATTENDANCE_RECORD",
];

#[derive(Clone, Copy)]
pub enum Command<'a> {
    Single(&'a Single, bool),
    Batch(&'a Batch),
    Submit(&'a Submit),
    Request(&'a Request),
    Decide(Action, &'a Decide),
}
pub trait Assessments: Calendar + Registry {
    fn assessment(&self, id: &str) -> Result<Option<Sheet>>;
    fn evaluations(&self, classes: &[ClassId]) -> Result<Vec<Sheet>>;
    fn assessment_results(&self, ids: &[String]) -> Result<Vec<Mark>>;
    fn results_by_id(&self, ids: &[String]) -> Result<Vec<Mark>>;
    fn store_assessment(&self, row: &Sheet) -> Result<()>;
    fn project_grading(&self, row: &Sheet, year: &YearId, roster: &[StudentId]) -> Result<()>;
    fn delete_assessment(&self, id: &str) -> Result<()>;
    fn store_result(&self, row: &Mark) -> Result<()>;
    fn grade_published(&self, period: &str, assessment: &str, student: &StudentId) -> Result<bool>;
    fn grade_correction(&self, id: &str) -> Result<Option<Correction>>;
    fn grade_corrections(&self, sheets: &[String]) -> Result<Vec<Correction>>;
    fn store_grade_correction(&self, row: &Correction) -> Result<()>;
    fn grade_replay(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Vec<String>>>;
    fn grade_commit(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        ids: &[String],
        now: Instant,
    ) -> Result<()>;
    fn conflict_in_class(&self, row: &Sheet) -> Result<bool>;
}
struct Context {
    class: Class,
    offer: ClassSubject,
    policy: Option<GradingPolicy>,
}
impl Context {
    fn load(repo: &impl Assessments, actor: &Actor, id: &OfferingId, period: &str) -> Result<Self> {
        let offer = repo
            .program(actor.year())?
            .offerings
            .into_iter()
            .find(|s| s.id == *id)
            .ok_or(Error::Forbidden)?;
        let class = repo.class(&offer.class_group_id)?;
        if class.school_id != actor.profile().school_id
            || actor.year().is_some_and(|y| *y != class.academic_year_id)
            || !repo.periods()?.iter().any(|p| {
                p.id == period
                    && p.school_id == class.school_id
                    && p.academic_year_id == class.academic_year_id
            })
        {
            return Err(Error::Forbidden);
        }
        let policy = repo
            .grades()?
            .into_iter()
            .find(|g| g.id == class.grade_level_id && g.school_id == class.school_id)
            .and_then(|g| g.policy(&class.academic_year_id).cloned());
        Ok(Self {
            class,
            offer,
            policy,
        })
    }
    fn permits(&self, actor: &Actor, row: &Sheet, permission: &str) -> bool {
        actor.assessment_access(permission, &self.class, &self.offer, Some(row))
    }
    fn authorize(
        repo: &impl Assessments,
        actor: &Actor,
        row: &Sheet,
        permissions: &[&str],
    ) -> Result<Self> {
        let context = Self::load(repo, actor, &row.class_subject_id, &row.period_id)?;
        if context.class.id != row.class_group_id
            || !permissions
                .iter()
                .any(|key| context.permits(actor, row, key))
        {
            return Err(Error::Forbidden);
        }
        Ok(context)
    }
}
fn load(
    repo: &impl Assessments,
    actor: &Actor,
    id: &str,
    permissions: &[&str],
) -> Result<(Sheet, Context)> {
    let row = repo.assessment(id.trim())?.ok_or(Error::Forbidden)?;
    let context = Context::authorize(repo, actor, &row, permissions)?;
    Ok((row, context))
}
fn date(repo: &impl Assessments, row: &Sheet) -> Result<Instant> {
    let lesson = if let Some(id) = &row.lesson_session_id {
        let l = repo.lesson(id)?;
        if l.class_group_id != row.class_group_id || l.class_subject_id != row.class_subject_id {
            return Err(Error::Forbidden);
        }
        Some(l.starts_at)
    } else {
        None
    };
    row.due_at.or(row.starts_at).or(lesson).ok_or_else(|| {
        conflict(
            "ASSESSMENT_DATE_REQUIRED",
            "An evaluation date is required to resolve its roster",
        )
    })
}
fn roster(repo: &impl Assessments, sheet: &Sheet) -> Result<Vec<StudentId>> {
    if sheet.marks_status == Stage::Submitted {
        return Ok(sheet.marks_review.roster_student_ids.clone());
    }
    repo.participants(
        &sheet.class_group_id,
        date(repo, sheet)?,
        Some(&sheet.class_subject_id),
    )
}
fn save(repo: &impl Assessments, row: &Sheet, context: &Context) -> Result<()> {
    repo.store_assessment(row)?;
    let ids = if row.marks_status == Stage::Submitted {
        row.marks_review.roster_student_ids.clone()
    } else {
        repo.participants(&row.class_group_id, date(repo, row)?, None)?
    };
    repo.project_grading(row, &context.class.academic_year_id, &ids)
}
fn persist(
    repo: &impl Assessments,
    actor: &Actor,
    row: Sheet,
    old: Option<&Sheet>,
    now: Instant,
) -> Result<Sheet> {
    let context = Context::authorize(repo, actor, &row, &[WRITE])?;
    let when = date(repo, &row)?;
    let changed = old.is_some_and(|prev| {
        prev.class_subject_id != row.class_subject_id
            || prev.lesson_session_id != row.lesson_session_id
            || prev.due_at != row.due_at
            || prev.starts_at != row.starts_at
    });
    if !context.offer.is_offered && (old.is_none() || changed && when >= now) {
        return Err(conflict(
            "CLASS_SUBJECT_NOT_OFFERED",
            "This class subject is not offered and cannot be assessed",
        ));
    }
    if row.starts_at.is_some()
        && repo.school_info()?.enforce_schedule_conflicts
        && repo.conflict_in_class(&row)?
    {
        return Err(conflict(
            "SCHEDULE_CONFLICT",
            "The class already has a scheduled occurrence",
        ));
    }
    let mut stored = row.clone();
    if let Some(old) = old {
        let results = repo.assessment_results(std::slice::from_ref(&row.id))?;
        if changed && !results.is_empty() {
            let eligible = roster(repo, &row)?;
            if results.iter().any(|m| !eligible.contains(&m.student_id)) {
                return Err(conflict(
                    "SUBJECT_ENROLLMENT_HISTORY_CONFLICT",
                    "The new occurrence date or subject would contradict saved marks or attendance",
                ));
            }
            if old.class_subject_id != row.class_subject_id {
                return Err(conflict(
                    "ASSESSMENT_RESULTS_ALREADY_RECORDED",
                    "This assessment already has marks",
                ));
            }
        }
        if results
            .iter()
            .any(|m| m.score.is_some_and(|s| s > row.max_score))
        {
            return Err(conflict(
                "SCORE_EXCEEDS_MAX_SCORE",
                "The maximum score would invalidate recorded marks",
            ));
        }
        // The entity save hook updates the stored sheet after assembling the command response.
        stored.advance(1)?;
    }
    save(repo, &stored, &context)?;
    Ok(row)
}
pub fn create(
    repo: &impl Assessments,
    actor: &Actor,
    input: Create,
    now: Instant,
) -> Result<Sheet> {
    let row = input.build(now)?;
    if let Some(existing) = repo.assessment(&row.id)? {
        Context::authorize(repo, actor, &existing, &[WRITE])?;
        let mut retry = row.clone();
        retry.created_at = existing.created_at;
        if retry == existing {
            return Ok(existing);
        }
        return Err(conflict(
            "MARKS_STATE_COMMAND_REQUIRED",
            "Marks review state is managed by review commands",
        ));
    }
    persist(repo, actor, row, None, now)
}
pub fn update(
    repo: &impl Assessments,
    actor: &Actor,
    input: Update,
    now: Instant,
) -> Result<Sheet> {
    let (before, _) = load(repo, actor, &input.assessment_id, &[WRITE])?;
    let mut sheet = before.clone();
    sheet.update(input)?;
    persist(repo, actor, sheet, Some(&before), now)
}
pub fn complete(
    repo: &impl Assessments,
    actor: &Actor,
    input: Complete,
    now: Instant,
) -> Result<Sheet> {
    let (before, _) = load(repo, actor, &input.assessment_id, &[WRITE])?;
    before.draft()?;
    let mut sheet = before.clone();
    sheet.completed_at = Some(input.completed_at.unwrap_or(now));
    persist(repo, actor, sheet, Some(&before), now)
}
pub fn remove(repo: &impl Assessments, actor: &Actor, id: &str) -> Result<()> {
    actor.require_staff(&actor.profile().school_id)?;
    let (sheet, _) = load(repo, actor, id, &[WRITE])?;
    sheet.draft()?;
    if !sheet.marks_review.history.is_empty() {
        return Err(conflict(
            "ASSESSMENT_REVIEW_HISTORY_RETAINED",
            "An evaluation with marks review history cannot be deleted",
        ));
    }
    if !repo
        .assessment_results(std::slice::from_ref(&sheet.id))?
        .is_empty()
    {
        return Err(conflict(
            "ASSESSMENT_HAS_MARKS",
            "Delete draft marks before deleting an evaluation",
        ));
    }
    repo.delete_assessment(&sheet.id)
}
pub fn single(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Single,
    compliance: bool,
    now: Instant,
) -> Result<Mark> {
    request_id(&mut cmd.request_id)?;
    cmd.id = required(&cmd.id)?;
    let batch = Batch {
        request_id: cmd.request_id.clone(),
        assessment_id: cmd.assessment_id.clone(),
        expected_revision: cmd.expected_revision,
        expected_grading_revision: cmd.expected_grading_revision,
        results: vec![Input {
            id: cmd.id.clone(),
            student_id: cmd.student_id.clone(),
            score: cmd.score,
            designation: cmd.designation,
            notes: cmd.notes.clone(),
            status: cmd.status,
        }],
    };
    write(repo, actor, &batch, Command::Single(&cmd, compliance), now)?
        .pop()
        .ok_or(Error::Storage)
}
pub fn record(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Batch,
    now: Instant,
) -> Result<Vec<Mark>> {
    request_id(&mut cmd.request_id)?;
    if !(1..=500).contains(&cmd.results.len()) {
        return Err(conflict(
            "MARK_BATCH_SIZE_INVALID",
            "A marks batch must contain 1–500 rows",
        ));
    }
    for input in &mut cmd.results {
        input.id = required(&input.id)?;
        input.notes = input.notes.as_deref().map(required).transpose()?
    }
    write(repo, actor, &cmd, Command::Batch(&cmd), now)
}
fn unlocked(repo: &impl Assessments, sheet: &Sheet, student: &StudentId) -> Result<()> {
    if repo.grade_published(&sheet.period_id, &sheet.id, student)? {
        return Err(conflict(
            "PUBLISHED_REPORT_CARD_IMMUTABLE",
            "A published report card is immutable",
        ));
    }
    Ok(())
}
fn write(
    repo: &impl Assessments,
    actor: &Actor,
    cmd: &Batch,
    key: Command<'_>,
    now: Instant,
) -> Result<Vec<Mark>> {
    let p = actor.profile();
    let (mut sheet, c) = load(repo, actor, &cmd.assessment_id, &[EDIT])?;
    if let Some(ids) = repo.grade_replay(p, key)? {
        let mut rows = repo.results_by_id(&ids)?;
        return ids
            .iter()
            .map(|id| {
                rows.iter()
                    .position(|r| &r.id == id && r.assessment_id == sheet.id)
                    .map(|i| rows.swap_remove(i))
                    .ok_or(Error::Forbidden)
            })
            .collect();
    }
    sheet.revision(cmd.expected_revision)?;
    sheet.draft()?;
    check_policy(cmd.expected_grading_revision, c.policy.as_ref())?;
    let eligible = roster(repo, &sheet)?;
    let ids = cmd.results.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
    let previous = repo.results_by_id(&ids)?;
    let existing = repo.assessment_results(std::slice::from_ref(&sheet.id))?;
    let mut students = HashSet::new();
    let mut unique = HashSet::new();
    let mut out = vec![];
    for input in &cmd.results {
        let prior = previous.iter().find(|m| m.id == input.id);
        if let Some(old) = prior {
            if old.assessment_id != sheet.id || old.student_id != input.student_id {
                return Err(conflict(
                    "MARK_TARGET_IMMUTABLE",
                    "A mark cannot be reassigned to another student or evaluation",
                ));
            }
        } else if !eligible.contains(&input.student_id) {
            return Err(conflict(
                "ACTIVE_ENROLLMENT_REQUIRED",
                "The student does not participate in the subject on the assessment date",
            ));
        }
        if !students.insert(&input.student_id)
            || !unique.insert(&input.id)
            || existing
                .iter()
                .any(|m| m.student_id == input.student_id && m.id != input.id)
        {
            return Err(conflict(
                "DUPLICATE_ASSESSMENT_MARK",
                "A student can have only one mark per evaluation",
            ));
        }
        unlocked(repo, &sheet, &input.student_id)?;
        let compliance = matches!(key, Command::Single(_, true));
        let (score, designation) = if compliance {
            (
                prior.and_then(|r| r.score),
                prior.and_then(|r| r.designation),
            )
        } else {
            (
                input.score,
                input
                    .designation
                    .or(input.score.map(|_| Designation::Scored)),
            )
        };
        let mut row = Mark {
            id: input.id.clone(),
            student_id: input.student_id.clone(),
            assessment_id: sheet.id.clone(),
            revision: prior.map_or(0, |m| m.revision),
            created_at: prior.map_or(now, |m| m.created_at),
            created_by: None,
            score,
            designation,
            status: if compliance {
                input.status
            } else {
                prior.and_then(|m| m.status).or(input.status)
            },
            notes: if compliance {
                input.notes.clone()
            } else {
                prior
                    .and_then(|m| m.notes.clone())
                    .or_else(|| input.notes.clone())
            },
            original_entry: prior.and_then(|m| m.original_entry.clone()),
            calculation: prior.and_then(|m| m.calculation.clone()),
        };
        row.notes = row.notes.as_deref().map(required).transpose()?;
        if prior.is_none_or(|m| m.score != score || m.designation != designation) {
            row.capture(&sheet, c.policy.as_ref())?;
            sheet.edited(&p.subject_id, &row.id)
        }
        out.push(row)
    }
    for row in &out {
        repo.store_result(row)?
    }
    sheet.advance(out.len() as u32)?;
    save(repo, &sheet, &c)?;
    repo.grade_commit(p, key, &ids, now)?;
    Ok(out)
}
pub fn submit(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Submit,
    now: Instant,
) -> Result<Sheet> {
    request_id(&mut cmd.request_id)?;
    let p = actor.profile();
    let key = Command::Submit(&cmd);
    let (mut row, c) = load(repo, actor, &cmd.assessment_id, &[EDIT])?;
    if repo.grade_replay(p, key)?.is_some() {
        return Ok(row);
    }
    row.revision(cmd.expected_revision)?;
    let mut results = repo.assessment_results(std::slice::from_ref(&row.id))?;
    let ids = roster(repo, &row)?;
    row.submit(&p.subject_id, ids, &results, now)?;
    for result in &mut results {
        result.advance()?;
        repo.store_result(result)?
    }
    save(repo, &row, &c)?;
    repo.grade_commit(p, key, std::slice::from_ref(&row.id), now)?;
    Ok(row)
}
fn correction(repo: &impl Assessments, p: &Profile, id: &str) -> Result<Correction> {
    repo.grade_correction(id)?
        .filter(|c| c.school_id == p.school_id)
        .ok_or(Error::Forbidden)
}
fn replay(repo: &impl Assessments, p: &Profile, key: Command<'_>) -> Result<Option<Correction>> {
    repo.grade_replay(p, key)?
        .map(|ids| correction(repo, p, ids.first().ok_or(Error::Storage)?))
        .transpose()
}
pub fn request(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Request,
    revise: bool,
    now: Instant,
) -> Result<Correction> {
    cmd.clean(revise)?;
    let p = actor.profile();
    let key = Command::Request(&cmd);
    let (sheet, c) = load(repo, actor, &cmd.assessment_id, &[EDIT])?;
    let prior = if let Some(id) = &cmd.correction_id {
        let old = correction(repo, p, id)?;
        if old.author_subject_id != p.subject_id || old.assessment_id != sheet.id {
            return Err(Error::Forbidden);
        }
        Some(old)
    } else {
        None
    };
    if let Some(row) = replay(repo, p, key)? {
        return Ok(row);
    }
    if let Some(old) = &prior {
        old.pending(cmd.expected_version.ok_or(Error::Forbidden)?)?
    }
    if sheet.marks_status != Stage::Submitted {
        return Err(conflict(
            "MARKS_NOT_SUBMITTED",
            "Submit the marks before requesting a correction",
        ));
    }
    sheet.revision(cmd.expected_revision)?;
    let grading = check_policy(cmd.expected_grading_revision, c.policy.as_ref())?;
    let ids = std::slice::from_ref(&sheet.id);
    let existing = repo.grade_corrections(ids)?;
    let marks = repo.assessment_results(ids)?;
    let mut seen = HashSet::new();
    let mut changes = vec![];
    for change in &cmd.changes {
        if !seen.insert(&change.result_id) {
            return Err(conflict(
                "DUPLICATE_ASSESSMENT_MARK",
                "Each mark may appear only once in a correction",
            ));
        }
        if existing.iter().any(|other| {
            other.status == "pending"
                && Some(&other.id) != cmd.correction_id.as_ref()
                && other
                    .changes
                    .iter()
                    .any(|m| m.result_id == change.result_id)
        }) {
            return Err(conflict(
                "MARKS_CORRECTION_PENDING",
                "A selected student already has a pending correction",
            ));
        }
        let row = marks
            .iter()
            .find(|m| {
                m.id == change.result_id
                    && sheet
                        .marks_review
                        .roster_student_ids
                        .contains(&m.student_id)
            })
            .ok_or(Error::Forbidden)?;
        unlocked(repo, &sheet, &row.student_id)?;
        let proposed = row.propose(&change.proposed, &sheet, c.policy.as_ref())?;
        changes.push(Change {
            result_id: row.id.clone(),
            student_id: row.student_id.clone(),
            revision: row.revision,
            before: row.values(),
            proposed: proposed.values(),
        })
    }
    let row = if let Some(mut old) = prior {
        old.revise(
            cmd.reason.clone(),
            changes,
            sheet.marks_revision,
            grading,
            now,
        )?;
        old
    } else {
        Correction {
            id: repo.generate_id(),
            school_id: p.school_id.clone(),
            assessment_id: sheet.id,
            status: "pending".into(),
            version: 0,
            base_revision: sheet.marks_revision,
            base_grading_revision: grading,
            author_subject_id: p.subject_id.clone(),
            reason: cmd.reason.clone(),
            changes,
            created_at: now,
            revisions: vec![],
            decided_at: None,
            decided_by: None,
            rejection_reason: None,
        }
    };
    repo.store_grade_correction(&row)?;
    repo.grade_commit(p, key, std::slice::from_ref(&row.id), now)?;
    Ok(row)
}
pub fn decide(
    repo: &impl Assessments,
    actor: &Actor,
    mut cmd: Decide,
    action: Action,
    now: Instant,
) -> Result<Correction> {
    request_id(&mut cmd.request_id)?;
    cmd.reason = cmd.reason.as_deref().map(required).transpose()?;
    if (action == Action::Reject) != cmd.reason.is_some() {
        return Err(Error::Invalid("Invalid decision reason"));
    }
    let p = actor.profile();
    let mut row = correction(repo, p, &cmd.correction_id)?;
    let withdraw = action == Action::Withdraw;
    let (mut sheet, c) = load(
        repo,
        actor,
        &row.assessment_id,
        &[if withdraw { EDIT } else { VALIDATE }],
    )?;
    if withdraw {
        if row.author_subject_id != p.subject_id {
            return Err(Error::Forbidden);
        }
    } else {
        actor.require_staff(&row.school_id)?;
        if !actor.class_access(VALIDATE, &c.class) {
            return Err(Error::Forbidden);
        }
        if row.author_subject_id == p.subject_id {
            return Err(conflict(
                "MARKS_SELF_APPROVAL",
                "The correction author cannot review their own request",
            ));
        }
    }
    let key = Command::Decide(action, &cmd);
    if let Some(existing) = replay(repo, p, key)? {
        return Ok(existing);
    }
    row.pending(cmd.expected_version)?;
    if action == Action::Approve {
        if sheet.marks_status != Stage::Submitted {
            return Err(conflict(
                "MARKS_NOT_SUBMITTED",
                "The evaluation must remain submitted",
            ));
        }
        check_policy(Some(row.base_grading_revision), c.policy.as_ref())?;
        let mut results = repo.assessment_results(std::slice::from_ref(&sheet.id))?;
        for change in &row.changes {
            unlocked(repo, &sheet, &change.student_id)?;
            let mark = results
                .iter_mut()
                .find(|r| r.id == change.result_id)
                .ok_or_else(|| conflict("MARKS_REVISION_CONFLICT", "A source mark changed"))?;
            mark.approve(change, &sheet, c.policy.as_ref())?;
            repo.store_result(mark)?;
        }
        sheet.advance(1)?;
        save(repo, &sheet, &c)?;
    }
    row.decide(action, p.subject_id.clone(), cmd.reason.clone(), now)?;
    repo.store_grade_correction(&row)?;
    repo.grade_commit(p, key, std::slice::from_ref(&row.id), now)?;
    Ok(row)
}

pub struct ReviewPage {
    pub sheet: Sheet,
    pub policy: Option<GradingPolicy>,
    pub students: Vec<Student>,
    pub results: Vec<Mark>,
    pub ranks: BTreeMap<String, (usize, usize)>,
    pub missing: Vec<StudentId>,
    pub published: Vec<String>,
    pub corrections: Vec<(Correction, Permissions)>,
    pub submit: bool,
    pub request: bool,
}
pub struct Permissions {
    pub review: bool,
    pub withdraw: bool,
}
fn permissions(actor: &Actor, c: &Class, row: &Correction) -> Permissions {
    let pending = row.status == "pending";
    let author = row.author_subject_id == actor.profile().subject_id;
    Permissions {
        review: pending
            && !author
            && actor.profile().kind == Kind::Staff
            && actor.class_access(VALIDATE, c),
        withdraw: pending && author && actor.class_access(EDIT, c),
    }
}
fn roster_with_marks(
    repo: &impl Assessments,
    sheet: &Sheet,
    results: &[Mark],
) -> Result<Vec<StudentId>> {
    let mut ids = roster(repo, sheet)?;
    for m in results {
        if !ids.contains(&m.student_id) {
            ids.push(m.student_id.clone())
        }
    }
    Ok(ids)
}
pub fn review(repo: &impl Assessments, actor: &Actor, id: &str) -> Result<ReviewPage> {
    let (sheet, c) = load(repo, actor, id, &[READ, VALIDATE])?;
    let keys = std::slice::from_ref(&sheet.id);
    let results = repo.assessment_results(keys)?;
    let ids = roster_with_marks(repo, &sheet, &results)?;
    let students = repo.students(&ids)?;
    let missing = ids
        .iter()
        .filter(|id| !results.iter().any(|m| m.student_id == **id && m.complete()))
        .cloned()
        .collect::<Vec<_>>();
    let mut published = vec![];
    for m in &results {
        if repo.grade_published(&sheet.period_id, &sheet.id, &m.student_id)? {
            published.push(m.id.clone())
        }
    }
    let history = repo.grade_corrections(keys)?;
    let editable = c.permits(actor, &sheet, EDIT);
    let submit =
        sheet.marks_status == Stage::Draft && !ids.is_empty() && missing.is_empty() && editable;
    let request = sheet.marks_status == Stage::Submitted
        && editable
        && results.iter().any(|m| {
            !published.contains(&m.id)
                && !history
                    .iter()
                    .any(|h| h.status == "pending" && h.changes.iter().any(|r| r.result_id == m.id))
        });
    let mut corrections = vec![];
    for mut row in history {
        if actor.profile().kind == Kind::Teacher {
            if row.author_subject_id != actor.profile().subject_id || row.status != "pending" {
                continue;
            }
            row.revisions.clear()
        }
        let allowed = permissions(actor, &c.class, &row);
        corrections.push((row, allowed))
    }
    let ranks = rankings(&sheet, &results);
    Ok(ReviewPage {
        sheet,
        policy: c.policy,
        students,
        results,
        ranks,
        missing,
        published,
        corrections,
        submit,
        request,
    })
}
pub struct Queue {
    pub items: Vec<(Correction, Sheet, Permissions)>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
}
pub fn queue(repo: &impl Assessments, actor: &Actor, q: corrections::Search) -> Result<Queue> {
    actor.require_staff(&actor.profile().school_id)?;
    let sheets = accessible(repo, actor, &[VALIDATE])?;
    let keys = sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let mut rows = repo.grade_corrections(&keys)?;
    let status = q.status.as_deref().unwrap_or("pending");
    let search = q.search.unwrap_or_default().trim().to_lowercase();
    let mut page = Queue {
        items: vec![],
        total: 0,
        offset: q.offset.unwrap_or(0),
        limit: q.limit.unwrap_or(25).clamp(1, 100),
    };
    rows.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    for row in rows {
        let sheet = sheets
            .iter()
            .find(|s| s.id == row.assessment_id)
            .ok_or(Error::Forbidden)?;
        if row.status != status
            || q.class_group_id
                .as_ref()
                .is_some_and(|id| id != &sheet.class_group_id)
            || q.period_id
                .as_ref()
                .is_some_and(|id| id != &sheet.period_id)
            || q.teacher_subject_id
                .as_ref()
                .is_some_and(|id| id != &row.author_subject_id)
            || q.student_id
                .as_ref()
                .is_some_and(|id| !row.changes.iter().any(|m| &m.student_id == id))
            || q.from.is_some_and(|at| row.created_at < at)
            || q.to.is_some_and(|at| row.created_at > at)
            || !search.is_empty()
                && ![&sheet.title, &row.reason]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&search))
        {
            continue;
        }
        if page.total >= page.offset && page.items.len() < page.limit {
            let allowed = permissions(actor, &repo.class(&sheet.class_group_id)?, &row);
            page.items.push((row, sheet.clone(), allowed))
        }
        page.total += 1;
    }
    Ok(page)
}
pub(crate) fn accessible(
    repo: &impl Assessments,
    actor: &Actor,
    keys: &[&str],
) -> Result<Vec<Sheet>> {
    if !matches!(actor.profile().kind, Kind::Teacher | Kind::Staff) {
        return Err(Error::Forbidden);
    }
    let classes = repo
        .classes()?
        .into_iter()
        .filter(|c| {
            c.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == c.academic_year_id)
        })
        .collect::<Vec<_>>();
    let ids = classes.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    let program = repo.program(actor.year())?;
    let rows = repo.evaluations(&ids)?;
    if !keys
        .iter()
        .any(|key| actor.profile().grants.iter().any(|g| &g.permission == key))
    {
        return Err(Error::Forbidden);
    }
    Ok(rows
        .into_iter()
        .filter(|row| {
            let Some(class) = classes.iter().find(|c| c.id == row.class_group_id) else {
                return false;
            };
            let Some(offer) = program
                .offerings
                .iter()
                .find(|s| s.id == row.class_subject_id)
            else {
                return false;
            };
            keys.iter()
                .any(|key| actor.assessment_access(key, class, offer, Some(row)))
        })
        .collect())
}
pub fn sheets(repo: &impl Assessments, actor: &Actor) -> Result<Vec<Sheet>> {
    if actor.profile().kind != Kind::Guardian {
        return accessible(repo, actor, VISIBLE);
    }
    let guardian = actor.require_guardian()?;
    let year = actor.year().ok_or(Error::Forbidden)?;
    let placements = repo
        .placements(guardian)?
        .into_iter()
        .filter(|(e, _)| e.academic_year_id == *year && actor.require_child(&e.student_id).is_ok())
        .map(|(e, _)| e)
        .collect::<Vec<_>>();
    let classes = placements
        .iter()
        .map(|e| e.class_group_id.clone())
        .collect::<Vec<_>>();
    let mut visible = vec![];
    for row in repo.evaluations(&classes)? {
        let ids = roster(repo, &row)?;
        if placements
            .iter()
            .any(|p| p.class_group_id == row.class_group_id && ids.contains(&p.student_id))
        {
            visible.push(row)
        }
    }
    Ok(visible)
}
pub fn marks(repo: &impl Assessments, actor: &Actor) -> Result<Vec<Mark>> {
    let family = actor.profile().kind == Kind::Guardian;
    let rows = if family {
        sheets(repo, actor)?
    } else {
        accessible(repo, actor, &[READ])?
    };
    let ids = rows
        .into_iter()
        .filter(|s| !family || s.marks_status == Stage::Submitted)
        .map(|s| s.id)
        .collect::<Vec<_>>();
    let mut results = repo.assessment_results(&ids)?;
    if family {
        results.retain(|m| actor.require_child(&m.student_id).is_ok())
    }
    Ok(results)
}
pub struct Evaluations {
    pub class: ClassId,
    pub name: Option<String>,
    pub total: u32,
    pub sheets: Vec<(Sheet, usize)>,
}
fn teaching(
    repo: &impl Assessments,
    actor: &Actor,
    offer: &OfferingId,
    period: &str,
) -> Result<Context> {
    if actor.profile().kind != Kind::Teacher {
        return Err(Error::Forbidden);
    }
    let c = Context::load(repo, actor, offer, period)?;
    if !actor.assessment_access(EDIT, &c.class, &c.offer, None) {
        return Err(Error::Forbidden);
    }
    Ok(c)
}
pub fn evaluations(
    repo: &impl Assessments,
    actor: &Actor,
    year: &YearId,
    id: &OfferingId,
    period: &str,
) -> Result<Evaluations> {
    let c = teaching(repo, actor, id, period)?;
    if c.class.academic_year_id != *year {
        return Err(Error::Forbidden);
    }
    let name = repo
        .program(Some(year))?
        .subjects
        .into_iter()
        .find(|s| s.id == c.offer.subject_id)
        .map(|s| s.name);
    let mut sheets = vec![];
    for row in repo.evaluations(std::slice::from_ref(&c.class.id))? {
        if row.class_subject_id != *id || row.period_id != period {
            continue;
        }
        let graded = repo
            .assessment_results(std::slice::from_ref(&row.id))?
            .iter()
            .filter(|r| r.complete())
            .count();
        sheets.push((row, graded));
    }
    let total = if sheets.is_empty() {
        0
    } else {
        repo.occupancy(&c.class.id)?
    };
    Ok(Evaluations {
        class: c.class.id,
        name,
        total,
        sheets,
    })
}
pub struct Editor {
    pub sheets: Vec<Sheet>,
    pub program: Program,
    pub size: u32,
    pub marks: Vec<(String, usize, Vec<Mark>)>,
}
pub fn editor(
    repo: &impl Assessments,
    actor: &Actor,
    id: &ClassId,
    period: &str,
) -> Result<Editor> {
    let class = repo.class(id)?;
    if class.school_id != actor.profile().school_id
        || actor.year().is_some_and(|y| *y != class.academic_year_id)
        || !repo.periods()?.iter().any(|p| {
            p.id == period
                && p.academic_year_id == class.academic_year_id
                && p.school_id == class.school_id
        })
    {
        return Err(Error::Forbidden);
    }
    let mut program = repo.program(Some(&class.academic_year_id))?;
    program.offerings.retain(|o| {
        o.class_group_id == *id
            && VISIBLE
                .iter()
                .any(|k| actor.assessment_access(k, &class, o, None))
    });
    if program.offerings.is_empty() && !VISIBLE.iter().any(|k| actor.class_access(k, &class)) {
        return Err(Error::Forbidden);
    }
    program
        .subjects
        .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    let mut sheets = vec![];
    let mut marks = vec![];
    for row in repo.evaluations(std::slice::from_ref(id))? {
        if row.period_id != period {
            continue;
        }
        let Some(o) = program
            .offerings
            .iter()
            .find(|s| s.id == row.class_subject_id)
        else {
            continue;
        };
        if actor.assessment_access(READ, &class, o, Some(&row)) {
            let results = repo.assessment_results(std::slice::from_ref(&row.id))?;
            let count = roster_with_marks(repo, &row, &results)?.len();
            marks.push((row.id.clone(), count, results))
        }
        sheets.push(row)
    }
    Ok(Editor {
        sheets,
        program,
        size: repo.occupancy(id)?,
        marks,
    })
}
pub struct Standing {
    pub student: Student,
    pub average: Option<f64>,
    pub calculation: Option<Calculation>,
    pub results: Vec<Mark>,
}
pub struct Summary {
    pub students: Vec<Standing>,
    pub class: ClassId,
    pub complete: bool,
    pub ready: bool,
    pub sheets: Vec<Sheet>,
    pub ranks: BTreeMap<String, (usize, usize)>,
    pub standings: BTreeMap<String, (usize, usize)>,
}
pub fn summary(
    repo: &impl Assessments,
    actor: &Actor,
    offer: &OfferingId,
    period: &str,
    now: Instant,
) -> Result<Summary> {
    let c = teaching(repo, actor, offer, period)?;
    let sheets = repo
        .evaluations(std::slice::from_ref(&c.class.id))?
        .into_iter()
        .filter(|s| {
            s.class_subject_id == *offer
                && s.period_id == period
                && s.marks_status == Stage::Submitted
        })
        .collect::<Vec<_>>();
    let results =
        repo.assessment_results(&sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>())?;
    let ranks = sheets.iter().flat_map(|s| rankings(s, &results)).collect();
    let mut ids = repo.participants(&c.class.id, now, Some(offer))?;
    for mark in &results {
        if !ids.contains(&mark.student_id) {
            ids.push(mark.student_id.clone())
        }
    }
    let mut members = repo.students(&ids)?;
    members.sort_by(|a, b| {
        a.last_name
            .cmp(&b.last_name)
            .then(a.first_name.cmp(&b.first_name))
    });
    let policy = c.policy.as_ref();
    let mut students = vec![];
    let mut scores = vec![];
    for student in members {
        let rows = results
            .iter()
            .filter(|m| m.student_id == student.id)
            .cloned()
            .collect::<Vec<_>>();
        let pairs = rows
            .iter()
            .filter_map(|r| Some((sheets.iter().find(|s| s.id == r.assessment_id)?, r)))
            .collect::<Vec<_>>();
        let average = average(&pairs, policy);
        if let Some(value) = average {
            scores.push((
                student.id.to_string(),
                round(value, policy.map(|p| &p.scale)),
            ))
        }
        let calculation = average
            .zip(policy)
            .map(|(v, p)| Calculation::describe(v, p))
            .transpose()?;
        students.push(Standing {
            student,
            results: rows,
            average,
            calculation,
        });
    }
    Ok(Summary {
        complete: students.len() == ids.len(),
        ready: policy.is_none_or(|p| p.status.as_deref() == Some("completed")),
        class: c.class.id,
        students,
        sheets,
        ranks,
        standings: competition(scores),
    })
}
pub fn period_marks(
    repo: &impl Assessments,
    actor: &Actor,
    id: &OfferingId,
    period: &str,
) -> Result<Vec<Mark>> {
    Context::load(repo, actor, id, period)?;
    let ids = sheets(repo, actor)?
        .into_iter()
        .filter(|s| s.class_subject_id == *id && s.period_id == period)
        .map(|s| s.id)
        .collect::<HashSet<_>>();
    Ok(marks(repo, actor)?
        .into_iter()
        .filter(|m| ids.contains(&m.assessment_id))
        .collect())
}
pub struct FamilyMark {
    pub mark: Mark,
    pub maximum: f64,
    pub rank: Option<(usize, usize)>,
}
pub fn child_result(
    repo: &impl Assessments,
    actor: &Actor,
    student: &StudentId,
    id: &str,
) -> Result<Option<FamilyMark>> {
    actor.require_guardian()?;
    if actor.require_child(student).is_err() {
        return Ok(None);
    }
    let Some(row) = sheets(repo, actor)?
        .into_iter()
        .find(|s| s.id == id && s.marks_status == Stage::Submitted)
    else {
        return Ok(None);
    };
    let results = repo.assessment_results(std::slice::from_ref(&row.id))?;
    let ranks = rankings(&row, &results);
    Ok(results
        .into_iter()
        .find(|m| m.student_id == *student)
        .map(|mark| FamilyMark {
            rank: ranks.get(&mark.id).copied(),
            mark,
            maximum: row.max_score,
        }))
}
/// A lesson supplies the date for evaluations that have no explicit time.
/// A changed date must not strand a recorded mark outside the participant roster.
pub(crate) fn moved(
    repo: &impl Assessments,
    class: &Class,
    lesson: &calendar::LessonSession,
) -> Result<()> {
    for mut row in repo
        .evaluations(std::slice::from_ref(&class.id))?
        .into_iter()
        .filter(|s| {
            s.lesson_session_id.as_ref() == Some(&lesson.id)
                && s.due_at.is_none()
                && s.starts_at.is_none()
        })
    {
        let eligible =
            repo.participants(&class.id, lesson.starts_at, Some(&row.class_subject_id))?;
        if repo
            .assessment_results(std::slice::from_ref(&row.id))?
            .iter()
            .any(|m| !eligible.contains(&m.student_id))
        {
            return Err(conflict(
                "SUBJECT_ENROLLMENT_HISTORY_CONFLICT",
                "The new occurrence date or subject would contradict saved marks or attendance",
            ));
        }
        row.advance(1)?;
        repo.store_assessment(&row)?;
        let ids = if row.marks_status == Stage::Submitted {
            row.marks_review.roster_student_ids.clone()
        } else {
            repo.participants(&class.id, lesson.starts_at, None)?
        };
        repo.project_grading(&row, &class.academic_year_id, &ids)?
    }
    Ok(())
}
