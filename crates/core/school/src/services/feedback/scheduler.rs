use super::*;
use chrono::Duration;

/// V1 advances scheduled campaigns on five-minute UTC ticks. A school can
/// wake for unrelated work between ticks, including just after scheduling
/// a campaign whose opening minute has already begun.
fn opening_tick(start: Instant, updated: Instant) -> Result<Instant> {
    let since = start.max(updated).timestamp_millis();
    let interval = Duration::minutes(5).num_milliseconds();
    let tick = since + (-since).rem_euclid(interval);
    Instant::from_timestamp_millis(tick).ok_or(Error::Storage)
}

/// Return the earliest absolute alarm time in milliseconds. The runtime combines this
/// with document leases, grading and pending profile projections.
pub fn advance(repo: &impl Feedback, now: Instant) -> Result<Option<i64>> {
    let mut next = None::<Instant>;
    let mut wake = |t: Instant| next = Some(next.map_or(t, |prev| prev.min(t)));
    for mut r in repo.rounds()? {
        let c = &r.campaign;
        if c.status == State::Scheduled
            && let Some(start) = c.opens_at
        {
            let due = opening_tick(start, c.updated_at)?;
            if due > now {
                wake(due);
                continue;
            }
            if c.closes_at.is_some_and(|end| end <= now) {
                continue;
            }
            // A schedule can temporarily lack students or teachers. Leave it editable.
            match transition(repo, &mut r, State::Open, None, now) {
                Ok(()) => repo.save_round(&r)?,
                Err(Error::Conflict(..)) => {
                    wake(now + Duration::minutes(5));
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        let c = &r.campaign;
        if c.status == State::Open
            && let Some(end) = c.closes_at
        {
            if end <= now {
                transition(repo, &mut r, State::Closed, None, now)?;
                repo.save_round(&r)?;
            } else if let Some(start) = c.opened_at {
                wake(end);
                let mid = start + Duration::milliseconds((end - start).num_milliseconds() / 2);
                let last = end - Duration::hours(48);
                for (when, event) in [(mid, "reminder.mid"), (last, "reminder.final")] {
                    if when <= start
                        || (event == "reminder.final"
                            && (when - mid).num_milliseconds().abs() <= 60000)
                    {
                        continue;
                    }
                    if when > now {
                        wake(when)
                    } else if repo
                        .slots(&c.id, None)?
                        .iter()
                        .any(|s| s.completed_at.is_none())
                    {
                        repo.feedback_event(c, event, now)?;
                    }
                }
            }
        }
        let c = &mut r.campaign;
        if matches!(
            c.status,
            State::Closed | State::Cancelled | State::Published
        ) && c.answers_purged_at.is_none()
            && let Some(at) = c.closed_at.or(c.cancelled_at)
        {
            let cutoff = at + Duration::days(90);
            let warn = cutoff - Duration::days(14);
            if now >= cutoff {
                repo.purge_answers(&c.id)?;
                c.answers_purged_at = Some(now);
                c.updated_at = now;
                repo.save_round(&r)?;
            } else if now >= warn {
                repo.feedback_event(c, "purge.warning", now)?;
                wake(cutoff)
            } else {
                wake(warn)
            }
        }
    }
    Ok(next.map(|v| v.timestamp_millis()))
}
