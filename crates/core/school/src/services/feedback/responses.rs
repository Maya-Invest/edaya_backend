use super::*;

pub(super) fn enrolled(
    repo: &impl Feedback,
    c: &Campaign,
    t: &Target,
    s: &StudentId,
) -> Result<bool> {
    Ok(repo.history(s)?.iter().any(|e| {
        e.active()
            && e.academic_year_id == c.academic_year_id
            && e.class_group_id == t.class_group_id
    }))
}
pub fn submit(repo: &impl Feedback, a: &Actor, mut q: Submission, now: Instant) -> Result<Receipt> {
    let guardian = a.require_guardian()?;
    a.require_child(&q.student_id)?;
    clean(&q.request_id, 200)?;
    if q.comment
        .as_ref()
        .is_some_and(|s| s.encode_utf16().count() > 2000)
    {
        return Err(fail(ANSWER, "Comments are limited to 2000 characters"));
    }
    q.comment = q
        .comment
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let cmd = Command::Submission(&q);
    if let Some(Outcome::Submitted(receipt)) = repo.prior(a.profile(), cmd)? {
        return Ok(receipt);
    }
    let r = round(repo, &q.campaign_id)?;
    let c = &r.campaign;
    if c.status != State::Open || c.closes_at.is_some_and(|v| now >= v) {
        return Err(fail(CLOSED, "This questionnaire is closed"));
    }
    q.validate(frozen(&r)?)?;
    let t = target(repo, &c.id, &q.target_id)?;
    if !enrolled(repo, c, &t, &q.student_id)? {
        return Err(fail(
            INELIGIBLE,
            "The student is no longer enrolled in this class",
        ));
    }
    let mut slot = repo.slot(&t.id, &q.student_id)?.ok_or_else(|| {
        fail(
            INELIGIBLE,
            "This student was not in the launch snapshot for this subject",
        )
    })?;
    let receipt = slot.receipt();
    if !receipt.already_completed {
        slot.completed_at = Some(now);
        slot.completing_guardian_id = Some(guardian.clone());
        repo.complete(
            &slot,
            &Response {
                id: repo.generate_id(),
                slot_id: slot.id.clone(),
                target_id: t.id.clone(),
                campaign_id: c.id.clone(),
                answers: q.answers.clone(),
                comment: q.comment.clone(),
                created_at: now,
            },
        )?;
    }
    repo.commit_feedback(
        a.profile(),
        cmd,
        &Outcome::Submitted(receipt.clone()),
        &t.id,
        now,
    )?;
    Ok(receipt)
}
pub fn moderate(repo: &impl Feedback, a: &Actor, q: Theme, now: Instant) -> Result<TargetInfo> {
    let mut t = target(repo, &q.campaign_id, &q.target_id)?;
    let teacher = evaluated(repo, &t)?;
    a.feedback_moderator(&teacher)?;
    clean(&q.request_id, 200)?;
    let cmd = Command::Theme(&q);
    if repo.prior(a.profile(), cmd)?.is_none() {
        let r = round(repo, &q.campaign_id)?;
        if !frozen(&r)?.allow_comment {
            return Err(fail(
                DISABLED,
                "Moderation is disabled when comments are off",
            ));
        }
        if r.campaign.status != State::Closed {
            return Err(fail(
                INVALID,
                "Themes can be drafted after close and before publish",
            ));
        }
        r.campaign.raw_available()?;
        t.theme_draft = Some(
            clean(&q.theme_draft, 8000)
                .map_err(|_| fail(ANSWER, "Theme draft must be between 1 and 8000 characters"))?,
        );
        repo.save_theme(&t)?;
        save_id(repo, a, cmd, &t.id, now)?;
    }
    let counts = repo.tally(&t.id)?;
    let snapshot = repo.snapshot(&t.id)?.is_some();
    Ok(info(a, &teacher, t, counts, snapshot))
}
