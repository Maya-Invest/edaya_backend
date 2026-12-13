use super::*;

pub(super) const MANAGE: &str = "FAMILY_FEEDBACK_CAMPAIGN_MANAGE";
pub(super) fn template(repo: &impl Feedback, id: &str) -> Result<Template> {
    repo.form(id)?
        .ok_or_else(|| fail(MISSING, "Family feedback template was not found"))
}
pub(super) fn active(repo: &impl Feedback, id: &str) -> Result<Template> {
    repo.form(id)?
        .filter(|v| v.archived_at.is_none())
        .ok_or_else(|| fail(TEMPLATE, "An active family feedback template is required"))
}
pub(super) fn round(repo: &impl Feedback, id: &str) -> Result<Round> {
    repo.round(id)?
        .ok_or_else(|| fail(MISSING, "Family feedback campaign was not found"))
}
pub(super) fn frozen(r: &Round) -> Result<&Frozen> {
    r.frozen
        .as_ref()
        .ok_or_else(|| fail(INVALID, "Campaign template snapshot is missing"))
}
pub(super) fn target(repo: &impl Feedback, campaign: &str, id: &str) -> Result<Target> {
    repo.target(id)?
        .filter(|t| t.campaign_id == campaign)
        .ok_or_else(|| fail(MISSING, "Family feedback target was not found"))
}
pub(super) fn evaluated(repo: &impl Feedback, t: &Target) -> Result<teaching::Teacher> {
    repo.teachers(Some(&t.teacher_id))?
        .pop()
        .ok_or(Error::Forbidden)
}
pub(super) fn save_id(
    repo: &impl Feedback,
    actor: &Actor,
    cmd: Command<'_>,
    id: &str,
    now: Instant,
) -> Result<()> {
    repo.commit_feedback(actor.profile(), cmd, &Outcome::Id(id.to_owned()), id, now)
}
