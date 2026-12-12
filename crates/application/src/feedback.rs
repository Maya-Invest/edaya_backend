//! All changes run in the school's transaction, including launch and publication.
use crate::{participation::Selections, people::Registry};
use edaya_authorization::Actor;
use edaya_domain::{feedback::*, *};
use std::collections::HashSet;
mod audience;
mod reads;
mod scheduler;
pub use audience::preview;
pub use reads::*;
pub use scheduler::advance;
const MANAGE: &str = "FAMILY_FEEDBACK_CAMPAIGN_MANAGE";
#[derive(Clone, Copy)]
pub enum Command<'a> {
    Form(&'static str, &'a FormEdit),
    Campaign(&'static str, &'a RoundEdit),
    Submission(&'a Submission),
    Theme(&'a Theme),
}
pub trait Feedback: Registry + Selections {
    fn forms(&self) -> Result<Vec<Template>>;
    fn form(&self, id: &str) -> Result<Option<Template>>;
    fn save_form(&self, row: &Template) -> Result<()>;
    fn rounds(&self) -> Result<Vec<Round>>;
    fn round(&self, id: &str) -> Result<Option<Round>>;
    fn save_round(&self, row: &Round) -> Result<()>;
    fn targets(&self, campaign: &str) -> Result<Vec<Target>>;
    fn target(&self, id: &str) -> Result<Option<Target>>;
    fn save_theme(&self, t: &Target) -> Result<()>;
    fn slots(&self, campaign: &str, students: Option<&[StudentId]>) -> Result<Vec<Slot>>;
    fn slot(&self, id: &str, student: &StudentId) -> Result<Option<Slot>>;
    fn launch(&self, targets: &[Target], slots: &[Slot]) -> Result<()>;
    fn remove_pending(&self, campaign: &str) -> Result<()>;
    fn tally(&self, target: &str) -> Result<Count>;
    fn complete(&self, row: &Slot, response: &Response) -> Result<()>;
    fn answers(&self, target: &str) -> Result<Vec<(SubjectId, Answers)>>;
    fn comments(&self, p: &Profile, target: &Target, now: Instant) -> Result<Vec<Comment>>;
    fn snapshot(&self, target: &str) -> Result<Option<Snapshot>>;
    fn publish_result(&self, row: &Snapshot) -> Result<()>;
    fn purge_answers(&self, id: &str) -> Result<()>;
    fn prior(&self, p: &Profile, cmd: Command<'_>) -> Result<Option<Outcome>>;
    fn commit_feedback(
        &self,
        p: &Profile,
        cmd: Command<'_>,
        outcome: &Outcome,
        id: &str,
        now: Instant,
    ) -> Result<()>;
    fn feedback_event(&self, campaign: &Campaign, event: &str, now: Instant) -> Result<()>;
}
fn template(repo: &impl Feedback, id: &str) -> Result<Template> {
    repo.form(id)?
        .ok_or_else(|| fail(MISSING, "Family feedback template was not found"))
}
fn active(repo: &impl Feedback, id: &str) -> Result<Template> {
    repo.form(id)?
        .filter(|v| v.archived_at.is_none())
        .ok_or_else(|| fail(TEMPLATE, "An active family feedback template is required"))
}
fn round(repo: &impl Feedback, id: &str) -> Result<Round> {
    repo.round(id)?
        .ok_or_else(|| fail(MISSING, "Family feedback campaign was not found"))
}
fn frozen(r: &Round) -> Result<&Frozen> {
    r.frozen
        .as_ref()
        .ok_or_else(|| fail(INVALID, "Campaign template snapshot is missing"))
}
fn target(repo: &impl Feedback, campaign: &str, id: &str) -> Result<Target> {
    repo.target(id)?
        .filter(|t| t.campaign_id == campaign)
        .ok_or_else(|| fail(MISSING, "Family feedback target was not found"))
}
fn evaluated(repo: &impl Feedback, t: &Target) -> Result<teaching::Teacher> {
    repo.teachers(Some(&t.teacher_id))?
        .pop()
        .ok_or(Error::Forbidden)
}
fn save_id(
    repo: &impl Feedback,
    actor: &Actor,
    cmd: Command<'_>,
    id: &str,
    now: Instant,
) -> Result<()> {
    repo.commit_feedback(actor.profile(), cmd, &Outcome::Id(id.to_owned()), id, now)
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Create,
    Update,
    Archive,
}
pub fn edit_template(
    repo: &impl Feedback,
    a: &Actor,
    verb: Edit,
    q: FormEdit,
    now: Instant,
) -> Result<Template> {
    a.feedback_access(MANAGE)?;
    clean(&q.request_id, 200)?;
    let cmd = Command::Form(
        match verb {
            Edit::Create => "createFamilyFeedbackTemplate",
            Edit::Update => "updateFamilyFeedbackTemplate",
            Edit::Archive => "archiveFamilyFeedbackTemplate",
        },
        &q,
    );
    if let Some(Outcome::Id(id)) = repo.prior(a.profile(), cmd)? {
        return template(repo, &id);
    }
    let mut form = if verb == Edit::Create {
        let id = q.id.clone().unwrap_or_else(|| repo.generate_id());
        clean(&id, 200)?;
        if repo.form(&id)?.is_some() {
            return Err(fail(INVALID, "Template already exists"));
        }
        Template {
            id,
            title: String::new(),
            description: None,
            questions: vec![],
            allow_comment: false,
            is_default: false,
            archived_at: None,
            created_at: now,
            updated_at: now,
        }
    } else {
        template(
            repo,
            q.id.as_deref()
                .ok_or(Error::Invalid("Missing template ID"))?,
        )?
    };
    if verb == Edit::Archive {
        if repo
            .rounds()?
            .iter()
            .any(|r| r.campaign.template_id == form.id && r.campaign.editable())
        {
            return Err(fail(
                "FAMILY_FEEDBACK_TEMPLATE_IN_USE",
                "Template is in use by a draft or scheduled campaign",
            ));
        }
        form.archived_at = Some(now);
        form.updated_at = now;
        form.is_default = false;
    } else {
        form.apply(q.clone(), now)?;
        form.questions.sort_by_key(|v| v.order);
        if form.is_default {
            for mut other in repo
                .forms()?
                .into_iter()
                .filter(|v| v.is_default && v.id != form.id)
            {
                other.is_default = false;
                other.updated_at = now;
                repo.save_form(&other)?;
            }
        }
    }
    repo.save_form(&form)?;
    save_id(repo, a, cmd, &form.id, now)?;
    Ok(form)
}
fn configure(repo: &impl Feedback, q: &RoundEdit, c: &mut Campaign, now: Instant) -> Result<()> {
    if !c.editable() {
        return Err(fail(
            INVALID,
            "Only draft or scheduled campaigns can be updated",
        ));
    }
    c.title = clean(q.title.as_ref().unwrap_or(&c.title), 200)?;
    if let Some(y) = &q.academic_year_id {
        c.academic_year_id = y.clone()
    }
    if let Some(p) = &q.academic_period_id {
        c.academic_period_id = p.clone()
    }
    if let Some(t) = &q.template_id {
        c.template_id = t.clone()
    }
    if let Some(classes) = &q.class_group_ids {
        let mut seen = HashSet::new();
        c.class_group_ids = classes
            .iter()
            .filter(|v| seen.insert(*v))
            .cloned()
            .collect();
    }
    if let Some(v) = q.opens_at {
        c.opens_at = v
    }
    if let Some(v) = q.closes_at {
        c.closes_at = v
    }
    c.updated_at = now;
    c.window()?;
    active(repo, &c.template_id)?;
    if !repo.has_year(&c.academic_year_id)? {
        return Err(fail(INVALID, "Academic year was not found"));
    }
    audience::period(repo, c)?;
    if c.class_group_ids.is_empty() || audience::classes(repo, c)?.len() != c.class_group_ids.len()
    {
        return Err(fail(
            CLASS,
            "Select at least one class in the academic year",
        ));
    }
    Ok(())
}
fn transition(
    repo: &impl Feedback,
    r: &mut Round,
    to: State,
    staff: Option<&ActorId>,
    now: Instant,
) -> Result<()> {
    let c = &mut r.campaign;
    c.change(to, now)?;
    match to {
        State::Scheduled => {
            active(repo, &c.template_id)?;
        }
        State::Open => {
            let form = active(repo, &c.template_id)?;
            let period = audience::period(repo, c)?;
            let classes = audience::classes(repo, c)?;
            if classes.is_empty() {
                return Err(fail(CLASS, "Select at least one class before opening"));
            }
            let selected = audience::resolve(
                repo,
                &c.id,
                &c.academic_year_id,
                &classes,
                period.as_ref(),
                now,
            )?;
            if selected.targets.is_empty() {
                return Err(fail(
                    NO_TARGETS,
                    "No active subject teacher assignments exist for the selected classes",
                ));
            }
            if selected.slots.is_empty() {
                return Err(fail(
                    NO_SLOTS,
                    "No eligible students are enrolled in the selected classes and subjects",
                ));
            }
            r.frozen = Some(form.freeze());
            repo.launch(&selected.targets, &selected.slots)?;
            repo.feedback_event(c, "opened", now)?;
        }
        State::Closed | State::Cancelled => repo.remove_pending(&c.id)?,
        State::Published => {
            let staff = staff.ok_or(Error::Forbidden)?;
            let template = r.frozen.as_ref().ok_or(Error::Storage)?;
            for t in repo.targets(&c.id)? {
                let payload = aggregate(
                    template,
                    &repo.answers(&t.id)?,
                    &repo.tally(&t.id)?,
                    t.theme_draft,
                );
                repo.publish_result(&Snapshot {
                    payload,
                    target_id: t.id,
                    campaign_id: c.id.clone(),
                    teacher_id: t.teacher_id,
                    published_at: now,
                    published_by_staff_id: staff.clone(),
                })?;
            }
            repo.feedback_event(c, "published", now)?;
        }
        _ => {}
    }
    Ok(())
}
pub fn change_campaign(
    repo: &impl Feedback,
    a: &Actor,
    to: Option<State>,
    q: RoundEdit,
    now: Instant,
) -> Result<Summary> {
    a.feedback_access(if to == Some(State::Published) {
        "FAMILY_FEEDBACK_PUBLISH"
    } else {
        MANAGE
    })?;
    clean(&q.request_id, 200)?;
    let cmd = Command::Campaign(
        match to {
            Some(State::Draft) => "createFamilyFeedbackCampaign",
            None => "updateFamilyFeedbackCampaign",
            Some(State::Scheduled) => "scheduleFamilyFeedbackCampaign",
            Some(State::Open) => "openFamilyFeedbackCampaign",
            Some(State::Closed) => "closeFamilyFeedbackCampaign",
            Some(State::Cancelled) => "cancelFamilyFeedbackCampaign",
            Some(State::Published) => "publishFamilyFeedbackCampaign",
            Some(State::Archived) => "archiveFamilyFeedbackCampaign",
        },
        &q,
    );
    if let Some(Outcome::Id(id)) = repo.prior(a.profile(), cmd)? {
        return summary(repo, &round(repo, &id)?);
    }
    let mut r = if to == Some(State::Draft) {
        let id = q.id.clone().unwrap_or_else(|| repo.generate_id());
        clean(&id, 200)?;
        if repo.round(&id)?.is_some() {
            return Err(fail(INVALID, "Campaign already exists"));
        }
        Round {
            frozen: None,
            campaign: Campaign {
                id,
                title: String::new(),
                status: State::Draft,
                academic_year_id: q
                    .academic_year_id
                    .clone()
                    .ok_or(Error::Invalid("Academic year required"))?,
                academic_period_id: None,
                template_id: String::new(),
                class_group_ids: vec![],
                opens_at: None,
                closes_at: None,
                opened_at: None,
                closed_at: None,
                cancelled_at: None,
                published_at: None,
                archived_at: None,
                answers_purged_at: None,
                created_at: now,
                updated_at: now,
            },
        }
    } else {
        round(
            repo,
            q.id.as_deref()
                .ok_or(Error::Invalid("Missing campaign ID"))?,
        )?
    };
    match to {
        Some(State::Draft) | None => configure(repo, &q, &mut r.campaign, now)?,
        Some(s) => transition(repo, &mut r, s, Some(&a.profile().actor_id), now)?,
    }
    repo.save_round(&r)?;
    save_id(repo, a, cmd, &r.campaign.id, now)?;
    summary(repo, &r)
}
fn enrolled(repo: &impl Feedback, c: &Campaign, t: &Target, s: &StudentId) -> Result<bool> {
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
    a.feedback_moderator(&evaluated(repo, &t)?)?;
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
    info(repo, a, t)
}
