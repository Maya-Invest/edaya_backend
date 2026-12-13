use super::*;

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
pub(super) fn transition(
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
