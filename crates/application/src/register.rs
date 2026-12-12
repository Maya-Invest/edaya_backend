use crate::{
    corrections::Corrections,
    records::{self, Collection, Comparison, Condition, Query, Reader, Records, YearScopes},
};
use edaya_authorization::Actor;
use edaya_domain::{attendance::Record, register::*, *};
pub(crate) const MARK_READ: &[&str] =
    &["ATTENDANCE_READ", "ATTENDANCE_RECORD", "ATTENDANCE_MANAGE"];
pub trait Register: Corrections + Reader {
    fn history_page(&self, q: &Page, marks: &YearScopes, labels: &YearScopes) -> Result<History>;
    fn sheet_mark(&self, sheet: &SheetId, student: &StudentId) -> Result<Record>;
    fn justify(&self, row: &Record) -> Result<()>;
}
pub fn history(repo: &impl Register, actor: &Actor, q: &Page) -> Result<History> {
    student_access(repo, actor, &q.student, q.limit)?;
    let classes = repo.classes()?;
    let years = repo.school_years()?;
    let marks = records::year_scopes(actor, &years, &classes, MARK_READ)?;
    if marks.is_empty() {
        return Err(Error::Forbidden);
    }
    let labels = records::year_scopes(
        actor,
        &years,
        &classes,
        &[
            "TIMETABLE_READ",
            "TIMETABLE_MANAGE",
            "GRADE_MANAGE",
            "ATTENDANCE_RECORD",
            "CLASS_LOGBOOK_READ",
            "CLASS_LOGBOOK_MANAGE",
            "DISCIPLINE_CREATE",
        ],
    )?;
    repo.history_page(q, &marks, &labels)
}
pub(crate) fn student_access(
    repo: &impl Register,
    actor: &Actor,
    student: &StudentId,
    limit: usize,
) -> Result<()> {
    let p = actor.profile();
    actor.require_staff(&p.school_id)?;
    if !repo
        .staff(&p.actor_id)?
        .is_some_and(|row| row.account_kind == "human" && row.school_id == p.school_id)
    {
        return Err(Error::Forbidden);
    }
    if !(1..=100).contains(&limit) {
        return Err(Error::Invalid("Invalid history limit"));
    }
    let found = records::read(
        repo,
        actor,
        Collection::Students,
        Query {
            filter: Condition::Compare("id", Comparison::Equal, student.to_string()),
            order: vec![],
            count: true,
            offset: 0,
            limit: 1,
        },
    )?;
    if !matches!(found, Records::Count(1)) {
        return Err(Error::Forbidden);
    }
    Ok(())
}
fn authorize(repo: &impl Register, actor: &Actor, row: &Record, key: &str) -> Result<()> {
    actor.require_staff(&row.school_id)?;
    let sheet = repo.sheet(&row.sheet_id)?.ok_or(Error::Forbidden)?;
    let class = repo.class(&sheet.class_group_id)?;
    if sheet.school_id != row.school_id
        || actor.year().is_some_and(|y| *y != class.academic_year_id)
        || !actor.class_access(key, &class)
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub fn ask(repo: &impl Register, actor: &Actor, input: Justification) -> Result<Record> {
    let mut record = repo.mark(&input.attendance_id)?;
    if record.entry.student_id != input.student_id {
        return Err(Error::Forbidden);
    }
    authorize(repo, actor, &record, "ATTENDANCE_MANAGE")?;
    if input.reason.trim().is_empty() {
        return Err(Error::Invalid("Reason is required"));
    }
    record.justification_status = "pending".into();
    record.review.reason = Some(input.reason.trim().into());
    repo.justify(&record)?;
    Ok(record)
}
pub fn review(repo: &impl Register, actor: &Actor, input: Review, now: Instant) -> Result<Record> {
    let mut record = repo.sheet_mark(&input.sheet()?, &input.student_id)?;
    authorize(repo, actor, &record, "ATTENDANCE_VALIDATE")?;
    input.apply(&mut record, &actor.profile().actor_id, now)?;
    repo.justify(&record)?;
    Ok(record)
}
