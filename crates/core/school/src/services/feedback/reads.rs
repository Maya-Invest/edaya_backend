use super::*;
use crate::ports::feedback::CampaignFacts;
use std::{cmp::Reverse, collections::HashMap};
pub fn templates(repo: &impl Feedback, a: &Actor, archived: bool) -> Result<Vec<Template>> {
    a.feedback_reader()?;
    let mut rows = repo.forms()?;
    rows.retain(|v| archived || v.archived_at.is_none());
    rows.sort_by(|a, b| (!a.is_default, &a.title, &a.id).cmp(&(!b.is_default, &b.title, &b.id)));
    Ok(rows)
}
pub fn get_template(repo: &impl Feedback, a: &Actor, id: &str) -> Result<Template> {
    a.feedback_reader()?;
    template(repo, id)
}
pub struct Summary {
    pub campaign: Campaign,
    pub title: String,
    pub comments: bool,
    pub targets: usize,
    pub slots: usize,
    pub completed: usize,
}
impl Summary {
    fn new(campaign: Campaign, frozen: Option<&Frozen>, facts: CampaignFacts) -> Self {
        let (title, comments) = match frozen {
            Some(f) => (f.title.clone(), f.allow_comment),
            None => (facts.template_title, facts.allow_comment),
        };
        Self {
            campaign,
            title,
            comments,
            targets: facts.targets,
            slots: facts.slots,
            completed: facts.completed,
        }
    }
}
pub(super) fn summary(repo: &impl Feedback, r: &Round) -> Result<Summary> {
    let (_, facts) = repo
        .campaign_facts(&[&r.campaign.id], None)?
        .pop()
        .ok_or(Error::Storage)?;
    Ok(Summary::new(r.campaign.clone(), r.frozen.as_ref(), facts))
}
pub fn list(repo: &impl Feedback, a: &Actor, q: &Filter) -> Result<Vec<Summary>> {
    a.feedback_reader()?;
    let mut rounds = repo.rounds()?;
    rounds.retain(|r| {
        let c = &r.campaign;
        q.academic_year_id
            .as_ref()
            .is_none_or(|y| y == &c.academic_year_id)
            && q.campaign_id.as_ref().is_none_or(|id| id == &c.id)
            && q.status.is_none_or(|s| s == c.status)
    });
    let ids = rounds
        .iter()
        .map(|r| r.campaign.id.as_str())
        .collect::<Vec<_>>();
    let mut facts = repo
        .campaign_facts(&ids, q.teacher_id.as_ref())?
        .into_iter()
        .collect::<HashMap<_, _>>();
    Ok(rounds
        .into_iter()
        .filter_map(|r| {
            let row = facts.remove(&r.campaign.id)?;
            Some(Summary::new(r.campaign, r.frozen.as_ref(), row))
        })
        .collect())
}
pub struct TargetInfo {
    pub target: Target,
    pub counts: Count,
    pub snapshot: bool,
    pub moderate: bool,
}
pub(super) fn info(
    a: &Actor,
    teacher: &teaching::Teacher,
    mut target: Target,
    counts: Count,
    snapshot: bool,
) -> TargetInfo {
    if teacher.subject_id.as_ref() == Some(&a.profile().subject_id) {
        target.theme_draft = None
    }
    TargetInfo {
        counts,
        snapshot,
        moderate: a.feedback_moderator(teacher).is_ok(),
        target,
    }
}
pub struct Details {
    pub summary: Summary,
    pub template: Template,
    pub frozen: Option<Frozen>,
    pub targets: Vec<TargetInfo>,
}
pub fn details(repo: &impl Feedback, a: &Actor, id: &str) -> Result<Details> {
    a.feedback_reader()?;
    let r = round(repo, id)?;
    let rows = repo.target_tallies(id)?;
    let mut seen = HashSet::new();
    let ids = rows
        .iter()
        .map(|(t, _, _)| &t.teacher_id)
        .filter(|id| seen.insert(*id))
        .collect::<Vec<_>>();
    let teachers = repo
        .evaluated_teachers(&ids)?
        .into_iter()
        .map(|teacher| (teacher.id.clone(), teacher))
        .collect::<HashMap<_, _>>();
    let mut targets = Vec::with_capacity(rows.len());
    for (target, counts, snapshot) in rows {
        let teacher = teachers.get(&target.teacher_id).ok_or(Error::Forbidden)?;
        targets.push(info(a, teacher, target, counts, snapshot));
    }
    targets.sort_by(|a, b| order(&a.target, &b.target));
    let template = template(repo, &r.campaign.template_id)?;
    let facts = CampaignFacts {
        template_title: template.title.clone(),
        allow_comment: template.allow_comment,
        targets: targets.len(),
        slots: targets.iter().map(|t| t.counts.eligible_slot_count).sum(),
        completed: targets.iter().map(|t| t.counts.completed_slot_count).sum(),
    };
    Ok(Details {
        summary: Summary::new(r.campaign, r.frozen.as_ref(), facts),
        template,
        frozen: r.frozen,
        targets,
    })
}
fn order(a: &Target, b: &Target) -> std::cmp::Ordering {
    (
        &a.class_name_snapshot,
        &a.subject_name_snapshot,
        &a.teacher_name_snapshot,
    )
        .cmp(&(
            &b.class_name_snapshot,
            &b.subject_name_snapshot,
            &b.teacher_name_snapshot,
        ))
}
pub struct Choices {
    pub forms: Vec<Template>,
    pub groups: Vec<(Class, usize, u32)>,
}
pub fn options(repo: &impl Feedback, a: &Actor, q: Filter) -> Result<Choices> {
    a.feedback_access(MANAGE)?;
    let y = q
        .academic_year_id
        .ok_or(Error::Invalid("Missing academic year"))?;
    let text = q.q.unwrap_or_default().trim().to_lowercase();
    let mut forms = templates(repo, a, false)?;
    forms.retain(|t| t.title.to_lowercase().contains(&text));
    let mut classes = repo
        .classes()?
        .into_iter()
        .filter(|c| {
            c.academic_year_id == y && a.class_visible(c) && c.name.to_lowercase().contains(&text)
        })
        .collect::<Vec<_>>();
    classes.sort_by(|a, b| (&a.name, a.id.as_str()).cmp(&(&b.name, b.id.as_str())));
    let assignments = audience::assignments(repo, "", &y, &classes)?;
    let mut groups = vec![];
    for c in classes {
        let teachers = assignments
            .targets
            .iter()
            .filter(|t| t.class_group_id == c.id)
            .count();
        let students = repo.occupancy(&c.id)?;
        groups.push((c, teachers, students))
    }
    Ok(Choices { forms, groups })
}
pub fn comments(
    repo: &impl Feedback,
    a: &Actor,
    id: &str,
    tid: &str,
    now: Instant,
) -> Result<Vec<Comment>> {
    let t = target(repo, id, tid)?;
    a.feedback_moderator(&evaluated(repo, &t)?)?;
    let r = round(repo, id)?;
    if !frozen(&r)?.allow_comment {
        return Err(fail(DISABLED, "Comments are disabled for this campaign"));
    }
    r.campaign.raw_available()?;
    repo.comments(a.profile(), &t, now)
}
pub struct Review {
    pub status: State,
    pub allow_comment: bool,
    pub targets: Vec<(Target, Aggregate)>,
}
pub fn review(repo: &impl Feedback, a: &Actor, id: &str, tid: Option<&str>) -> Result<Review> {
    a.feedback_reader()?;
    let r = round(repo, id)?;
    let targets = match tid {
        Some(t) => vec![target(repo, id, t)?],
        None => repo.targets(id)?,
    };
    let c = &r.campaign;
    let mut rows = vec![];
    if targets.is_empty() {
        return Err(fail(INVALID, "Aggregates are available after launch"));
    }
    for t in targets {
        let payload = if let Some(s) = repo.snapshot(&t.id)? {
            s.payload
        } else {
            c.raw_available()?;
            if !matches!(c.status, State::Open | State::Closed | State::Published) {
                return Err(fail(INVALID, "Aggregates are available after launch"));
            }
            aggregate(
                frozen(&r)?,
                &repo.answers(&t.id)?,
                &repo.tally(&t.id)?,
                t.theme_draft.clone(),
            )
        };
        rows.push((t, payload))
    }
    rows.sort_by(|a, b| order(&a.0, &b.0));
    Ok(Review {
        status: c.status,
        allow_comment: frozen(&r)?.allow_comment,
        targets: rows,
    })
}
pub struct Report {
    pub staff: bool,
    pub campaign: Campaign,
    pub target: Target,
    pub counts: Count,
    pub published: Option<Snapshot>,
}
pub fn reports(repo: &impl Feedback, a: &Actor, q: Filter, staff: bool) -> Result<Vec<Report>> {
    let teacher = if staff {
        a.feedback_reader()?;
        q.teacher_id.ok_or(Error::Invalid("Teacher required"))?
    } else {
        if a.profile().kind != Kind::Teacher {
            return Err(Error::Forbidden);
        }
        a.profile().actor_id.clone()
    };
    let mut rows = vec![];
    for r in repo.rounds()? {
        let c = r.campaign;
        if (!staff && c.status != State::Published)
            || q.academic_year_id
                .as_ref()
                .is_some_and(|y| y != &c.academic_year_id)
        {
            continue;
        }
        for mut t in repo.targets(&c.id)? {
            if t.teacher_id != teacher
                || q.class_group_id
                    .as_ref()
                    .is_some_and(|id| id != &t.class_group_id)
                || q.class_subject_id
                    .as_ref()
                    .is_some_and(|id| id != &t.class_subject_id)
            {
                continue;
            }
            let published = repo.snapshot(&t.id)?;
            if !staff && published.is_none() {
                continue;
            }
            t.theme_draft = None;
            let counts = if let Some(s) = &published {
                Count {
                    eligible_slot_count: s.payload.eligible_slot_count,
                    completed_slot_count: s.payload.completed_slot_count,
                    comment_count: 0,
                }
            } else {
                repo.tally(&t.id)?
            };
            rows.push(Report {
                staff,
                campaign: c.clone(),
                target: t,
                counts,
                published,
            })
        }
    }
    rows.sort_by(|a, b| {
        let key = |r: &Report| Reverse(r.campaign.published_at.or(r.campaign.closes_at));
        key(a).cmp(&key(b)).then(a.target.id.cmp(&b.target.id))
    });
    Ok(rows)
}
pub struct QuestionnaireTarget {
    pub class: String,
    pub subject: String,
    pub teacher: String,
    pub target_id: String,
    pub slot_id: String,
    pub student: StudentId,
    pub name: String,
    pub state: &'static str,
    pub completed: Option<Instant>,
}
fn item(
    repo: &impl Feedback,
    a: &Actor,
    c: &Campaign,
    t: &Target,
    s: Slot,
    student: &Student,
) -> Result<QuestionnaireTarget> {
    let state = s.state(
        c,
        a.require_guardian()?,
        s.completed_at.is_some() || enrolled(repo, c, t, &s.student_id)?,
    );
    Ok(QuestionnaireTarget {
        class: t.class_name_snapshot.clone(),
        subject: t.subject_name_snapshot.clone(),
        teacher: t.teacher_name_snapshot.clone(),
        target_id: t.id.clone(),
        slot_id: s.id,
        student: student.id.clone(),
        name: format!("{} {}", student.first_name, student.last_name)
            .trim()
            .into(),
        state,
        completed: s.completed_at,
    })
}
pub struct Available {
    pub campaign: Campaign,
    pub comments: bool,
    pub items: Vec<QuestionnaireTarget>,
}
pub fn available(
    repo: &impl Feedback,
    a: &Actor,
    student: Option<StudentId>,
) -> Result<Vec<Available>> {
    let guardian = a.require_guardian()?;
    if let Some(id) = &student {
        a.require_child(id)?
    }
    let children = repo
        .children(guardian)?
        .into_iter()
        .filter(|s| student.as_ref().is_none_or(|id| id == &s.id) && a.require_child(&s.id).is_ok())
        .collect::<Vec<_>>();
    if children.is_empty() {
        return Ok(vec![]);
    }
    let ids = children.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let mut rows = vec![];
    for r in repo.rounds()? {
        let c = r.campaign;
        if c.editable() {
            continue;
        }
        let slots = repo.slots(&c.id, Some(&ids))?;
        if slots.is_empty() {
            continue;
        }
        let targets = repo.targets(&c.id)?;
        let mut items = vec![];
        for s in slots {
            let student = children
                .iter()
                .find(|v| v.id == s.student_id)
                .ok_or(Error::Forbidden)?;
            let t = targets
                .iter()
                .find(|t| t.id == s.target_id)
                .ok_or(Error::Storage)?;
            items.push(item(repo, a, &c, t, s, student)?)
        }
        items.sort_by(|a, b| {
            (&a.name, &a.subject, &a.teacher).cmp(&(&b.name, &b.subject, &b.teacher))
        });
        rows.push(Available {
            campaign: c,
            comments: r.frozen.is_some_and(|f| f.allow_comment),
            items,
        })
    }
    rows.sort_by_key(|r| r.campaign.status != State::Open);
    Ok(rows)
}
pub fn questionnaire(
    repo: &impl Feedback,
    a: &Actor,
    id: &str,
    tid: &str,
    student: StudentId,
) -> Result<(Campaign, Frozen, QuestionnaireTarget)> {
    a.require_child(&student)?;
    let r = round(repo, id)?;
    let t = target(repo, id, tid)?;
    let s = repo.slot(tid, &student)?.ok_or_else(|| {
        fail(
            INELIGIBLE,
            "No questionnaire is available for this student and subject",
        )
    })?;
    let child = repo.student(&student)?;
    let row = item(repo, a, &r.campaign, &t, s, &child)?;
    Ok((r.campaign, r.frozen.ok_or(Error::Storage)?, row))
}

pub fn teacher_report(repo: &impl Feedback, a: &Actor, id: &str) -> Result<Report> {
    reports(repo, a, Filter::default(), false)?
        .into_iter()
        .find(|r| r.target.id == id)
        .ok_or(Error::Forbidden)
}

impl Available {
    pub fn progress(&self) -> (usize, usize) {
        let completed = self.items.iter().filter(|v| v.completed.is_some()).count();
        let pending = self.items.iter().filter(|v| v.state == "open").count();
        (completed, pending)
    }
}
impl Report {
    /// A short summary must not disclose themes from a suppressed result.
    pub fn summary(mut self) -> Self {
        if let Some(snapshot) = &mut self.published
            && snapshot.payload.overall_suppressed
        {
            snapshot.payload.themes = None;
        }
        self
    }
}
