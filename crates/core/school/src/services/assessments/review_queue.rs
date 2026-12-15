use super::*;

pub struct ReviewPage {
    pub sheet: Sheet,
    pub policy: Option<GradingPolicy>,
    pub students: Vec<Student>,
    pub results: Vec<Mark>,
    pub ranks: BTreeMap<String, (usize, usize)>,
    pub missing: Vec<StudentId>,
    pub published: Vec<String>,
    pub corrections: Vec<(Correction, Permissions)>,
    pub submit: bool,
    pub request: bool,
}
pub struct Permissions {
    pub review: bool,
    pub withdraw: bool,
}
pub(crate) fn permissions(actor: &Actor, c: &Class, row: &Correction) -> Permissions {
    let pending = row.status == "pending";
    let author = row.author_subject_id == actor.profile().subject_id;
    Permissions {
        review: pending
            && !author
            && actor.profile().kind == Kind::Staff
            && actor.class_access(VALIDATE, c),
        withdraw: pending && author && actor.class_access(EDIT, c),
    }
}

pub fn review(repo: &impl Assessments, actor: &Actor, id: &str) -> Result<ReviewPage> {
    let (sheet, c) = load(repo, actor, id, &[READ, VALIDATE])?;
    let keys = std::slice::from_ref(&sheet.id);
    let results = repo.assessment_results(keys)?;
    let ids = roster_with_marks(repo, &sheet, &results)?;
    let students = repo.students(&ids)?;
    let missing = ids
        .iter()
        .filter(|id| !results.iter().any(|m| m.student_id == **id && m.complete()))
        .cloned()
        .collect::<Vec<_>>();
    let mut published = vec![];
    for m in &results {
        if repo.grade_published(&sheet.period_id, &sheet.id, &m.student_id)? {
            published.push(m.id.clone())
        }
    }
    let history = repo.grade_corrections(keys)?;
    let editable = c.permits(actor, &sheet, EDIT);
    let submit =
        sheet.marks_status == Stage::Draft && !ids.is_empty() && missing.is_empty() && editable;
    let request = sheet.marks_status == Stage::Submitted
        && editable
        && results.iter().any(|m| {
            !published.contains(&m.id)
                && !history
                    .iter()
                    .any(|h| h.status == "pending" && h.changes.iter().any(|r| r.result_id == m.id))
        });
    let mut corrections = vec![];
    for mut row in history {
        if actor.profile().kind == Kind::Teacher {
            if row.author_subject_id != actor.profile().subject_id || row.status != "pending" {
                continue;
            }
            row.revisions.clear()
        }
        let allowed = permissions(actor, &c.class, &row);
        corrections.push((row, allowed))
    }
    let ranks = rankings(&sheet, &results);
    Ok(ReviewPage {
        sheet,
        policy: c.policy,
        students,
        results,
        ranks,
        missing,
        published,
        corrections,
        submit,
        request,
    })
}
pub struct Queue {
    pub items: Vec<(Correction, Sheet, Permissions)>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
}
pub fn queue(repo: &impl Assessments, actor: &Actor, q: corrections::Search) -> Result<Queue> {
    actor.require_staff(&actor.profile().school_id)?;
    let sheets = accessible(repo, actor, &[VALIDATE])?;
    let keys = sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let mut rows = repo.grade_corrections(&keys)?;
    let status = q.status.as_deref().unwrap_or("pending");
    let search = q.search.unwrap_or_default().trim().to_lowercase();
    let mut page = Queue {
        items: vec![],
        total: 0,
        offset: q.offset.unwrap_or(0),
        limit: q.limit.unwrap_or(25).clamp(1, 100),
    };
    rows.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    for row in rows {
        let sheet = sheets
            .iter()
            .find(|s| s.id == row.assessment_id)
            .ok_or(Error::Forbidden)?;
        if row.status != status
            || q.class_group_id
                .as_ref()
                .is_some_and(|id| id != &sheet.class_group_id)
            || q.period_id
                .as_ref()
                .is_some_and(|id| id != &sheet.period_id)
            || q.teacher_subject_id
                .as_ref()
                .is_some_and(|id| id != &row.author_subject_id)
            || q.student_id
                .as_ref()
                .is_some_and(|id| !row.changes.iter().any(|m| &m.student_id == id))
            || q.from.is_some_and(|at| row.created_at < at)
            || q.to.is_some_and(|at| row.created_at > at)
            || !search.is_empty()
                && ![&sheet.title, &row.reason]
                    .iter()
                    .any(|v| v.to_lowercase().contains(&search))
        {
            continue;
        }
        if page.total >= page.offset && page.items.len() < page.limit {
            let allowed = permissions(actor, &repo.class(&sheet.class_group_id)?, &row);
            page.items.push((row, sheet.clone(), allowed))
        }
        page.total += 1;
    }
    Ok(page)
}
