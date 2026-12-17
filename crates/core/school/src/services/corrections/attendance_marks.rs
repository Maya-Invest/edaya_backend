use super::*;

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

use crate::{
    domain::school_life::attendance::Occurrence, ports::school_life::Attendance,
    services::school_life::attendance,
};

pub struct ReviewedRecord {
    pub record: Record,
    pub pending: Option<Correction>,
}
fn reviewed(repo: &impl Corrections, actor: &Actor, record: Record) -> Result<ReviewedRecord> {
    let pending = personal_request(repo, actor, &record)?;
    Ok(ReviewedRecord { record, pending })
}
pub fn lesson_records(
    repo: &(impl Corrections + Attendance),
    actor: &Actor,
    lessons: Vec<LessonId>,
) -> Result<Vec<ReviewedRecord>> {
    if lessons.len() > 500 {
        return Err(Error::Invalid("Too many sheets"));
    }
    let mut rows = vec![];
    let mut seen = std::collections::HashSet::new();
    for lesson in lessons {
        if seen.insert(lesson.clone()) {
            let occurrence = Occurrence::Lesson {
                lesson_session_id: lesson,
            };
            for record in attendance::teacher_records(repo, actor, &occurrence)? {
                rows.push(reviewed(repo, actor, record)?);
            }
        }
    }
    Ok(rows)
}
pub struct ReviewedCall {
    pub call: attendance::Call,
    pub pending: Vec<Option<Correction>>,
}
pub fn review_call(
    repo: &(impl Corrections + Attendance),
    actor: &Actor,
    occurrence: &Occurrence,
    now: Instant,
) -> Result<ReviewedCall> {
    let call = attendance::call(repo, actor, occurrence, now)?;
    let pending = call
        .records
        .iter()
        .map(|r| personal_request(repo, actor, r))
        .collect::<Result<Vec<_>>>()?;
    Ok(ReviewedCall { call, pending })
}
