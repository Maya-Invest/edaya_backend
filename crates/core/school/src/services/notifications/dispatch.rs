//! A commit reserves a single channel. The caller sends only after commit.
//! On ambiguous provider outcomes we stop instead of risking a duplicate.
use crate::domain::notifications::messaging;
use crate::domain::{
    notifications::{
        delivery::*,
        dispatch::{Scope, *},
        messaging::Account,
    },
    *,
};
use crate::ports::notifications::Queue;
use crate::{
    ports::communications::Communications,
    services::{Selection, current_session},
};

fn authorized(
    repo: &impl Queue,
    a: &Account,
    scope: &Scope,
    message: &Message,
    now: Instant,
) -> Result<bool> {
    let summary = &message.summary;
    if summary.school_id != a.school_id
        || summary.recipient_id.as_ref() != Some(&a.profile_id)
        || summary.recipient_kind != Some(a.kind)
        || message.subject_id != a.subject_id
    {
        return Ok(false);
    }
    let event = summary.event_key.as_deref().unwrap_or_default();
    let year = match scope {
        Scope::Correction(group, _) => Some(repo.class(group)?.academic_year_id),
        Scope::Feedback(id) if a.kind == Kind::Staff => {
            repo.round(id)?.map(|v| v.campaign.academic_year_id)
        }
        _ => None,
    };
    if a.kind == Kind::Student {
        let Some(s) = repo.registered_student(&StudentId::new(a.profile_id.as_str())?)? else {
            return Ok(false);
        };
        if s.status != "active"
            || s.subject_id.as_ref() != Some(&a.subject_id)
            || s.school_id != a.school_id
        {
            return Ok(false);
        }
    }
    let actor = if a.kind == Kind::Student {
        None
    } else {
        let principal = Principal {
            subject: a.subject_id.clone(),
            assurance: Assurance::Verified,
            teacher_scope: None,
        };
        let selection = Selection {
            kind: Some(a.kind),
            actor_id: Some(a.profile_id.clone()),
            year,
        };
        match current_session(repo, &a.school_id, &principal, selection, now) {
            Ok(s) => Some(s.actor),
            Err(Error::Storage) => return Err(Error::Storage),
            Err(_) => return Ok(false),
        }
    };
    match scope {
        Scope::Student(id) => {
            if a.kind == Kind::Student {
                return Ok(a.profile_id.as_str() == id.as_str());
            }
            Ok(a.kind == Kind::Guardian
                && repo
                    .contacts_for(std::slice::from_ref(id))?
                    .into_iter()
                    .any(|(link, g)| {
                        g.id == a.profile_id
                            && g.has_access
                            && g.subject_id.as_ref() == Some(&a.subject_id)
                            && g.school_id == a.school_id
                            && link.school_id == a.school_id
                            && link.student_id == *id
                            && link.guardian_id == a.profile_id
                            && match event {
                                "attendance.recorded" => link.receives_attendance_alerts,
                                "assessment.result_recorded" | "report_card.published" => {
                                    link.receives_academic_reports
                                }
                                _ => true,
                            }
                    }))
        }
        Scope::Announcement(year) => {
            let Some(id) = summary.announcement_id.as_ref() else {
                return Ok(false);
            };
            repo.is_recipient(id, year.as_ref(), now, a)
        }
        Scope::Conversation(id) => {
            let Some(actor) = actor else { return Ok(false) };
            let access =
                crate::domain::access::authorization::conversation::scope(&actor, true, now)?;
            if a.kind == Kind::Staff && !(access.school && access.reply) {
                return Ok(false);
            }
            Ok(repo.thread(&access, id)?.is_some_and(|t| {
                crate::domain::access::authorization::conversation::allowed(&access, &t).is_ok()
            }))
        }
        Scope::Correction(group, workflow) => {
            let Some(actor) = actor else { return Ok(false) };
            if matches!(
                event,
                "teacher_correction.approved" | "teacher_correction.rejected"
            ) {
                return Ok(matches!(a.kind, Kind::Teacher | Kind::Staff));
            }
            let class = repo.class(group)?;
            Ok(if workflow == "marks" {
                actor.class_access("GRADE_VALIDATE", &class)
            } else {
                crate::services::corrections::can_review(&actor, &class, workflow)
            })
        }
        Scope::Feedback(id) => {
            let Some(round) = repo.round(id)? else {
                return Ok(false);
            };
            let campaign = round.campaign;
            if event == "family_feedback.purge_reminder" {
                return Ok(a.kind == Kind::Staff
                    && campaign.answers_purged_at.is_none()
                    && campaign
                        .closed_at
                        .or(campaign.cancelled_at)
                        .is_some_and(|t| now < t + chrono::Duration::days(90))
                    && actor.is_some_and(|a| {
                        a.feedback_access("FAMILY_FEEDBACK_CAMPAIGN_MANAGE").is_ok()
                    }));
            }
            if a.kind == Kind::Teacher {
                return Ok(campaign.status == feedback::State::Published
                    && crate::ports::feedback::Feedback::targets(repo, id)?
                        .iter()
                        .any(|v| v.teacher_id == a.profile_id));
            }
            if a.kind != Kind::Guardian
                || campaign.status != feedback::State::Open
                || campaign.closes_at.is_some_and(|at| at <= now)
            {
                return Ok(false);
            }
            let linked = repo.linked(&a.profile_id)?;
            Ok(!linked.is_empty()
                && repo
                    .slots(id, Some(&linked))?
                    .iter()
                    .any(|slot| slot.completed_at.is_none()))
        }
        Scope::Reminder(id) => {
            let students = match a.kind {
                Kind::Student => vec![StudentId::new(a.profile_id.as_str())?],
                Kind::Guardian => repo.linked(&a.profile_id)?,
                _ => return Ok(false),
            };
            if event == "assessment.due_soon" {
                let Some(task) = repo.assessment(id)? else {
                    return Ok(false);
                };
                let Some(due) = task.due_at else {
                    return Ok(false);
                };
                return Ok(task.completed_at.is_none()
                    && due >= now
                    && repo
                        .participants(&task.class_group_id, due, Some(&task.class_subject_id))?
                        .iter()
                        .any(|id| students.contains(id)));
            }
            let Some(v) = repo
                .calendar_event(id)?
                .filter(|e| e.school_id == a.school_id && e.end_date >= now)
            else {
                return Ok(false);
            };
            for class in repo.classes()?.iter().filter(|c| v.applies(c)) {
                if repo
                    .active_students(&class.id)?
                    .iter()
                    .any(|s| students.contains(&s.id))
                {
                    return Ok(true);
                }
            }
            Ok(false)
        }
    }
}
fn targets(
    repo: &impl Queue,
    a: &Account,
    event: &str,
    mut contacts: Contacts,
) -> Result<Vec<Target>> {
    let mut push = messaging::Settings::initial(a.kind).push_enabled;
    if a.kind == Kind::Staff {
        let Some(s) = repo.staff(&a.profile_id)?.filter(|s| {
            s.is_active && s.account_kind == "human" && s.subject_id.as_ref() == Some(&a.subject_id)
        }) else {
            return Ok(vec![]);
        };
        contacts.preferences = Some(messaging::Settings {
            email_enabled: s.notification_email.is_some() || s.email.is_some(),
            phone_enabled: s.notification_phone.is_some(),
            phone_method: messaging::Method::Sms,
            ..Default::default()
        });
        contacts.primary.email = s.notification_email.or(contacts.primary.email).or(s.email);
        contacts.primary.phone = s.notification_phone;
    } else if a.kind == Kind::Guardian {
        push = repo.guardian(&a.profile_id)?.push_notifications_enabled;
    }
    let settings = Communications::templates(repo)?;
    let channels = contacts.resolve(a, event, &settings, push);
    let devices = if channels.push {
        repo.devices(a)?
    } else {
        vec![]
    };
    Ok(channels.targets(devices))
}
pub fn reserve(
    repo: &impl Queue,
    candidate: Candidate,
    contacts: Contacts,
    at: Instant,
) -> Result<Option<Send>> {
    let id = candidate.id;
    let Some(scope) = repo.dispatch_scope(&id, candidate.version, at)? else {
        return Ok(None);
    };
    let account = candidate.account;
    let mut item = repo.delivery(&id)?.ok_or(Error::Storage)?;
    let event = item
        .message
        .summary
        .event_key
        .clone()
        .unwrap_or_else(|| "announcement.published".into());
    let options =
        if contacts.policy.active && authorized(repo, &account, &scope, &item.message, at)? {
            targets(repo, &account, &event, contacts)?
        } else {
            vec![]
        };
    let trail = item.trail.as_mut().ok_or(Error::Storage)?;
    if trail.channels.is_empty() {
        trail.channels = options
            .iter()
            .map(|t| init(&account.subject_id, t))
            .collect();
    }
    let mut send = None;
    for (index, channel) in trail.channels.iter_mut().enumerate() {
        if channel.status == "sending" {
            record(channel, Acknowledgment::Uncertain, at)?;
            continue;
        }
        if channel.status != "pending" {
            continue;
        }
        let Some(t) = options.iter().find(|t| t.key == channel.channel) else {
            channel.status = "cancelled".into();
            channel.failure_reason = Some("RECIPIENT_UNAVAILABLE".into());
            continue;
        };
        if send.is_some() {
            continue;
        }
        let attempt_id = begin(channel, repo.generate_id(), t, at);
        let route = match &scope {
            Scope::Feedback(_) if account.kind == Kind::Guardian => Some("/inbox/avis".into()),
            Scope::Feedback(_) if account.kind == Kind::Teacher => Some("/evaluations/avis".into()),
            Scope::Conversation(id) => Some(format!(
                "/inbox/conversation/{}",
                communications::component(id)
            )),
            _ => None,
        };
        send = Some(Send {
            delivery_id: id.clone(),
            school_id: account.school_id.clone(),
            event: event.clone(),
            attempt_id,
            idempotency_key: format!("{}:{}:{}", id.len(), id, index),
            method: t.method.clone(),
            destination: t.address.clone(),
            provider: t.provider.clone(),
            content: trail.snapshot.clone(),
            route,
        });
    }
    conclude(&mut item, at)?;
    repo.persist_attempt(
        &item,
        send.as_ref().map(|_| at + chrono::Duration::seconds(60)),
    )?;
    Ok(send)
}

pub fn finish(
    repo: &impl Queue,
    sent: &Send,
    outcome: Acknowledgment,
    at: Instant,
) -> Result<bool> {
    finish_attempt(
        repo,
        &sent.school_id,
        &sent.delivery_id,
        &sent.attempt_id,
        outcome,
        at,
    )
}

pub fn finish_attempt(
    repo: &impl Queue,
    school: &SchoolId,
    delivery_id: &str,
    attempt_id: &str,
    outcome: Acknowledgment,
    at: Instant,
) -> Result<bool> {
    let Some(mut item) = repo.delivery(delivery_id)? else {
        return Ok(false);
    };
    if &item.message.summary.school_id != school {
        return Ok(false);
    }
    let Some(channel) = item.trail.as_mut().and_then(|trail| {
        trail
            .channels
            .iter_mut()
            .find(|c| c.current_attempt_id.as_deref() == Some(attempt_id) && c.status == "sending")
    }) else {
        return Ok(false);
    };
    record(channel, outcome, at)?;
    let retry = (channel.status == "pending")
        .then(|| at + chrono::Duration::seconds(10_i64.pow(channel.attempts.len() as u32)));
    conclude(&mut item, at)?;
    repo.persist_attempt(&item, retry)?;
    Ok(true)
}

/// Update only the provider trail. A transport read is not an inbox read,
/// and a failed receipt must never reopen a dispatch lease.
pub fn whatsapp_receipt(
    repo: &impl Queue,
    school: &SchoolId,
    delivery_id: &str,
    attempt_id: &str,
    mut receipt: Receipt,
) -> Result<bool> {
    let Some(mut item) = repo.delivery(delivery_id)? else {
        return Ok(false);
    };
    if &item.message.summary.school_id != school {
        return Ok(false);
    }
    let Some(trail) = &mut item.trail else {
        return Ok(false);
    };
    let Some(channel) = trail.channels.iter_mut().find(|c| {
        c.method.as_deref() == Some("whatsapp")
            && c.current_attempt_id.as_deref() == Some(attempt_id)
    }) else {
        return Ok(false);
    };
    if channel.status == "sending" {
        return Err(Error::Storage);
    }
    let Some(attempt) = channel.attempts.last() else {
        return Ok(false);
    };
    if attempt.attempt_id != attempt_id
        || !advances_receipt(
            &receipt.status,
            receipt.occurred_at.timestamp(),
            attempt
                .receipts
                .last()
                .map(|r| (r.status.as_str(), r.occurred_at.timestamp())),
        )
    {
        return Ok(false);
    }
    // A lease expiry can retire an attempt after the provider owner has
    // already committed acceptance. Only the matched ledger can confirm it.
    let reconcile = channel.status == "uncertain"
        && attempt.status == "uncertain"
        && attempt.provider_message_id.is_none();
    let at = attempt.updated_at.max(receipt.occurred_at);
    if reconcile {
        record(
            channel,
            Acknowledgment::Accepted {
                provider_message_id: receipt.provider_message_id.clone(),
            },
            at,
        )?;
    } else if attempt.status != "sent"
        || attempt.provider_message_id.as_ref() != Some(&receipt.provider_message_id)
    {
        return Ok(false);
    }
    let attempt = channel.attempts.last_mut().ok_or(Error::Storage)?;
    receipt.destination = attempt.destination.clone();
    channel.transport_status = Some(receipt.status.clone());
    attempt.transport_status = channel.transport_status.clone();
    attempt.updated_at = at;
    attempt.receipts.push(receipt);
    if reconcile {
        conclude(&mut item, at)?;
    }
    repo.persist_receipt(&item)?;
    Ok(true)
}
