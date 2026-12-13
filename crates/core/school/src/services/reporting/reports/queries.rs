use super::*;

pub fn period(repo: &impl Reports, actor: &Actor, id: &str) -> Result<Period> {
    repo.periods()?
        .into_iter()
        .find(|r| {
            r.id == id
                && r.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == r.academic_year_id)
        })
        .ok_or(Error::Forbidden)
}
pub(super) fn visible(actor: &Actor, class: &Class, report: &Report) -> bool {
    if class.school_id != actor.profile().school_id
        || report.class_group_id != class.id
        || report.academic_year_id != class.academic_year_id
        || actor.year().is_some_and(|y| *y != report.academic_year_id)
    {
        return false;
    }
    if actor.profile().kind == Kind::Guardian {
        return report.published() && actor.require_child(&report.student_id).is_ok();
    }
    ["REPORT_CARD_READ", "GRADE_READ"]
        .iter()
        .any(|key| actor.report_access(key, class, &report.student_id))
}
fn project(actor: &Actor, mut row: Report) -> Report {
    if actor.profile().kind == Kind::Guardian {
        row.revised_draft = None;
        row.publication_history.clear()
    }
    if row.calculation_stale {
        row.rank = None;
        row.class_size = None;
        Section::visit(&mut row.section_results, &mut |s| {
            s.rank = None;
            s.participant_count = None
        })
    }
    row
}
pub fn list(repo: &impl Reports, actor: &Actor) -> Result<Vec<Report>> {
    if actor.profile().kind != Kind::Guardian
        && !actor
            .profile()
            .grants
            .iter()
            .any(|g| matches!(g.permission.as_str(), "REPORT_CARD_READ" | "GRADE_READ"))
    {
        return Err(Error::Forbidden);
    }
    let classes = repo
        .classes()?
        .into_iter()
        .filter(|c| {
            c.school_id == actor.profile().school_id
                && actor.year().is_none_or(|y| *y == c.academic_year_id)
        })
        .collect::<Vec<_>>();
    let rows = repo.report_rows(
        &classes.iter().map(|c| c.id.clone()).collect::<Vec<_>>(),
        None,
    )?;
    rows.into_iter()
        .filter(|r| classes.iter().any(|c| visible(actor, c, r)))
        .map(|r| Ok(project(actor, repo.visible_report(r)?)))
        .collect()
}
pub struct Roster {
    pub items: Vec<(String, Student, Option<Report>)>,
    pub matched: usize,
    pub generated: usize,
    pub published: usize,
    pub filled: usize,
    pub remaining: usize,
    pub missing_values: bool,
    pub missing_grading: bool,
}
pub fn roster(
    repo: &impl Reports,
    actor: &Actor,
    q: &RosterQuery,
    after: Option<(String, String)>,
) -> Result<Roster> {
    let p = period(repo, actor, &q.period_id)?;
    let class = repo.class(&q.class_group_id)?;
    let kind = actor.profile().kind;
    if class.academic_year_id != p.academic_year_id
        || class.school_id != p.school_id
        || !matches!(kind, Kind::Staff | Kind::Teacher)
    {
        return Err(Error::Forbidden);
    }
    if q.q.as_ref().is_some_and(|s| s.chars().count() > 200)
        || !matches!(q.view.as_deref(), None | Some("summary" | "roster"))
        || !matches!(
            q.status.as_deref(),
            None | Some("published" | "draft" | "none")
        )
    {
        return Err(Error::Invalid("Invalid class report filter"));
    }
    let can_read = |key: &str| {
        let scope = actor.student_scope(key, &p.academic_year_id, std::slice::from_ref(&class));
        scope.all || !scope.ids.is_empty() || !scope.classes.is_empty()
    };
    if !(can_read("STUDENT_READ") && can_read("ENROLLMENT_READ")
        || can_read("REPORT_CARD_READ")
        || can_read("GRADE_READ"))
    {
        return Err(Error::Forbidden);
    }
    let reports = repo
        .report_rows(std::slice::from_ref(&class.id), Some(&p.id))?
        .into_iter()
        .filter(|r| visible(actor, &class, r))
        .collect::<Vec<_>>();
    let mut page = Roster {
        items: vec![],
        matched: 0,
        generated: reports.len(),
        published: 0,
        filled: 0,
        remaining: 0,
        missing_values: false,
        missing_grading: false,
    };
    for report in &reports {
        let needs =
            |s| kind != Kind::Teacher || actor.report_comment(&class, &report.student_id, s);
        let missing = usize::from(
            needs(None)
                && report
                    .teacher_comment
                    .as_ref()
                    .is_none_or(|s| s.trim().is_empty()),
        ) + Section::flat(&report.section_results)
            .iter()
            .filter(|s| needs(Some(s)) && s.comment.as_ref().is_none_or(|s| s.trim().is_empty()))
            .count();
        page.published += usize::from(report.published());
        page.remaining += missing;
        page.filled += usize::from(missing == 0);
    }
    if q.view.as_deref() == Some("summary") {
        return Ok(page);
    }
    let query = q.q.as_deref().unwrap_or_default().to_lowercase();
    let after = after
        .map(|(name, id)| directory::french_sort_key(&name).map(|key| (key, id)))
        .transpose()?;
    let mut ordered = Vec::new();
    for pupil in repo.active_students(&class.id)? {
        if !["STUDENT_READ", "ENROLLMENT_READ"]
            .iter()
            .all(|key| actor.report_access(key, &class, &pupil.id))
        {
            continue;
        }
        let name = format!("{} {}", pupil.first_name, pupil.last_name)
            .trim()
            .to_owned();
        let row = reports.iter().find(|r| r.student_id == pupil.id);
        if !name.to_lowercase().contains(&query)
            || q.status
                .as_ref()
                .is_some_and(|s| s != row.map_or("none", |r| r.status.as_str()))
        {
            continue;
        }
        if let Some(r) = row {
            page.missing_values |= r.rank.is_none()
                || r.class_size.is_none()
                || r.rank > r.class_size
                || r.overall_average.is_none() && r.grading.is_none();
            page.missing_grading |= r.overall_average.is_some() && r.grading.is_none();
            for s in Section::flat(&r.section_results) {
                if s.weight > 0. && s.grading.is_none() {
                    page.missing_values |= s.average.is_none();
                    page.missing_grading |= s.average.is_some()
                }
            }
        }
        page.matched += 1;
        let key = (directory::french_sort_key(&name)?, pupil.id.to_string());
        if after.as_ref().is_none_or(|a| *a < key) {
            ordered.push((key, (name, pupil, row.cloned())))
        }
    }
    ordered.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    page.items = ordered.into_iter().map(|(_, item)| item).collect();
    Ok(page)
}
