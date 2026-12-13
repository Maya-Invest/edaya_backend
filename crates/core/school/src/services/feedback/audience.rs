use super::*;
use crate::domain::academics::{
    catalog::Period,
    teaching::{AssignmentStatus, Teaching},
};
use std::collections::HashMap;

pub(super) fn period(repo: &impl Feedback, c: &Campaign) -> Result<Option<Period>> {
    let Some(id) = &c.academic_period_id else {
        return Ok(None);
    };
    repo.periods()?
        .into_iter()
        .find(|p| &p.id == id && p.academic_year_id == c.academic_year_id)
        .map(Some)
        .ok_or_else(|| {
            fail(
                INVALID,
                "Academic period must belong to the selected academic year",
            )
        })
}
pub(super) fn classes(repo: &impl Feedback, c: &Campaign) -> Result<Vec<Class>> {
    Ok(repo
        .classes()?
        .into_iter()
        .filter(|v| v.academic_year_id == c.academic_year_id && c.class_group_ids.contains(&v.id))
        .collect())
}
#[derive(Default)]
pub(super) struct Audience {
    pub targets: Vec<Target>,
    pub slots: Vec<Slot>,
    pub warnings: Vec<Warning>,
}
pub(super) fn assignments(
    repo: &impl Feedback,
    id: &str,
    year: &YearId,
    classes: &[Class],
) -> Result<Audience> {
    let mut out = Audience::default();
    let program = repo.program(Some(year))?;
    let mut offered = HashMap::new();
    for o in program.offerings.iter().filter(|o| o.is_offered) {
        let Some(c) = classes.iter().find(|c| c.id == o.class_group_id) else {
            continue;
        };
        let name = program
            .subjects
            .iter()
            .find(|s| s.id == o.subject_id)
            .map_or("Subject", |s| &s.name);
        offered.insert(&o.id, (o, c, name));
    }
    let teachers = repo.teachers(None)?;
    let mut assigned = HashSet::new();
    for row in repo.assignments(None, Some(year))? {
        if row.status != AssignmentStatus::Active {
            continue;
        }
        let Teaching::Subject { class_subject_id } = row.teaching else {
            continue;
        };
        let Some(&(o, c, name)) = offered.get(&class_subject_id) else {
            continue;
        };
        let Some(t) = teachers
            .iter()
            .find(|t| t.id == row.teacher_id && t.is_active && t.school_id == c.school_id)
        else {
            continue;
        };
        assigned.insert(&o.id);
        out.targets.push(Target {
            id: format!("fft:{id}:{}", row.id),
            campaign_id: id.to_owned(),
            class_group_id: c.id.clone(),
            class_subject_id,
            teacher_assignment_id: row.id,
            teacher_id: t.id.clone(),
            subject_id: o.subject_id.clone(),
            class_name_snapshot: c.name.clone(),
            subject_name_snapshot: name.to_owned(),
            teacher_name_snapshot: format!("{} {}", t.first_name, t.last_name)
                .trim()
                .to_owned(),
            theme_draft: None,
        });
    }
    for o in &program.offerings {
        if !assigned.contains(&o.id)
            && let Some(&(_, c, name)) = offered.get(&o.id)
        {
            out.warnings.push(Warning {
                code: "UNASSIGNED_CLASS_SUBJECT".into(),
                class_group_id: c.id.clone(),
                class_name: c.name.clone(),
                class_subject_id: o.id.clone(),
                subject_name: name.into(),
            })
        }
    }
    Ok(out)
}
pub(super) fn resolve(
    repo: &impl Feedback,
    id: &str,
    year: &YearId,
    classes: &[Class],
    period: Option<&Period>,
    now: Instant,
) -> Result<Audience> {
    let mut out = assignments(repo, id, year, classes)?;
    let ids = out
        .targets
        .iter()
        .map(|t| t.class_subject_id.clone())
        .collect::<Vec<_>>();
    let mut eligible = HashMap::new();
    for (e, p) in repo.offering_selections(&ids)? {
        if e.active()
            && &e.academic_year_id == year
            && period.map_or_else(
                || p.effective_at(now),
                |v| p.overlaps_until(v.start_date, v.end_date),
            )
        {
            eligible
                .entry((e.class_group_id, p.class_subject_id))
                .or_insert_with(HashSet::new)
                .insert(e.student_id);
        }
    }
    for target in &out.targets {
        let Some(students) = eligible.get(&(
            target.class_group_id.clone(),
            target.class_subject_id.clone(),
        )) else {
            continue;
        };
        let mut sorted = students.iter().collect::<Vec<_>>();
        sorted.sort_by_key(|s| s.as_str());
        for student in sorted {
            out.slots.push(Slot {
                id: format!("ffs:{id}:{}:{student}", target.id),
                campaign_id: id.to_owned(),
                target_id: target.id.clone(),
                student_id: student.clone(),
                completing_guardian_id: None,
                completed_at: None,
            })
        }
    }
    Ok(out)
}
pub fn preview(repo: &impl Feedback, a: &Actor, q: Filter, now: Instant) -> Result<Preview> {
    a.feedback_access(MANAGE)?;
    let mut result = Preview {
        campaign_id: q.campaign_id.clone().unwrap_or_default(),
        class_count: 0,
        target_count: 0,
        eligible_student_count: 0,
        eligible_slot_count: 0,
        completed_slot_count: 0,
        warnings: vec![],
        blockers: vec![],
    };
    let existing = q
        .campaign_id
        .as_ref()
        .map(|id| round(repo, id).map(|v| v.campaign))
        .transpose()?;
    let Some(y) = q
        .academic_year_id
        .or_else(|| existing.as_ref().map(|c| c.academic_year_id.clone()))
    else {
        result.blockers.push(INVALID.into());
        return Ok(result);
    };
    let tid = q
        .template_id
        .or_else(|| existing.as_ref().map(|c| c.template_id.clone()))
        .unwrap_or_default();
    if repo.form(&tid)?.is_none_or(|f| f.archived_at.is_some()) {
        result.blockers.push(TEMPLATE.into())
    }
    let ids = q
        .class_group_ids
        .or_else(|| existing.as_ref().map(|c| c.class_group_ids.clone()))
        .unwrap_or_default()
        .into_iter()
        .collect::<HashSet<_>>();
    if ids.is_empty() {
        result.blockers.push(CLASS.into())
    }
    let period_id = q
        .academic_period_id
        .or_else(|| existing.as_ref().and_then(|c| c.academic_period_id.clone()));
    let period = repo
        .periods()?
        .into_iter()
        .find(|v| Some(&v.id) == period_id.as_ref() && v.academic_year_id == y);
    if period_id.is_some() && period.is_none() {
        result.blockers.push(INVALID.into())
    }
    let classes = repo
        .classes()?
        .into_iter()
        .filter(|v| v.academic_year_id == y && ids.contains(&v.id))
        .collect::<Vec<_>>();
    result.class_count = classes.len();
    if ids.len() != classes.len() {
        result.blockers.push(CLASS.into())
    }
    let id = &result.campaign_id;
    let audience = if existing.is_some_and(|c| !c.editable()) {
        Audience {
            targets: repo.targets(id)?,
            slots: repo.slots(id, None)?,
            warnings: vec![],
        }
    } else if !classes.is_empty() {
        let audience = resolve(repo, id, &y, &classes, period.as_ref(), now)?;
        if audience.targets.is_empty() {
            result.blockers.push(NO_TARGETS.into())
        } else if audience.slots.is_empty() {
            result.blockers.push(NO_SLOTS.into())
        }
        audience
    } else {
        Audience::default()
    };
    result.target_count = audience.targets.len();
    result.eligible_slot_count = audience.slots.len();
    result.completed_slot_count = audience
        .slots
        .iter()
        .filter(|s| s.completed_at.is_some())
        .count();
    result.eligible_student_count = audience
        .slots
        .iter()
        .map(|s| &s.student_id)
        .collect::<HashSet<_>>()
        .len();
    result.warnings = audience.warnings;
    Ok(result)
}
