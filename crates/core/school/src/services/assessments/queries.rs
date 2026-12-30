use super::*;
use std::collections::HashMap;

pub fn sheets(repo: &impl Assessments, actor: &Actor) -> Result<Vec<Sheet>> {
    if actor.profile().kind != Kind::Guardian {
        return accessible(repo, actor, VISIBLE);
    }
    let guardian = actor.require_guardian()?;
    let year = actor.year().ok_or(Error::Forbidden)?;
    let placements = repo
        .placements(guardian)?
        .into_iter()
        .filter(|(e, _)| e.academic_year_id == *year && actor.require_child(&e.student_id).is_ok())
        .map(|(e, _)| e)
        .collect::<Vec<_>>();
    let classes = placements
        .iter()
        .map(|e| e.class_group_id.clone())
        .collect::<Vec<_>>();
    let mut visible = vec![];
    for row in repo.evaluations(&classes)? {
        let ids = roster(repo, &row)?;
        if placements
            .iter()
            .any(|p| p.class_group_id == row.class_group_id && ids.contains(&p.student_id))
        {
            visible.push(row)
        }
    }
    Ok(visible)
}
pub fn marks(repo: &impl Assessments, actor: &Actor) -> Result<Vec<Mark>> {
    let family = actor.profile().kind == Kind::Guardian;
    let rows = if family {
        sheets(repo, actor)?
    } else {
        accessible(repo, actor, &[READ])?
    };
    let ids = rows
        .into_iter()
        .filter(|s| !family || s.marks_status == Stage::Submitted)
        .map(|s| s.id)
        .collect::<Vec<_>>();
    let mut results = repo.assessment_results(&ids)?;
    if family {
        results.retain(|m| actor.require_child(&m.student_id).is_ok())
    }
    Ok(results)
}
// Limit transient mark documents to 100 rosters. The editor still returns every
// readable mark, while the list keeps only the counts between batches.
const SHEETS_PER_BATCH: usize = 100;

pub struct Evaluations {
    pub class: ClassId,
    pub name: Option<String>,
    pub total: u32,
    pub sheets: Vec<(Sheet, usize)>,
}
fn teaching(
    repo: &impl Assessments,
    actor: &Actor,
    offer: &OfferingId,
    period: &str,
) -> Result<Context> {
    if actor.profile().kind != Kind::Teacher {
        return Err(Error::Forbidden);
    }
    let c = Context::load(repo, actor, offer, period)?;
    if !actor.assessment_access(EDIT, &c.class, &c.offer, None) {
        return Err(Error::Forbidden);
    }
    Ok(c)
}
pub fn evaluations(
    repo: &impl Assessments,
    actor: &Actor,
    year: &YearId,
    id: &OfferingId,
    period: &str,
) -> Result<Evaluations> {
    let c = teaching(repo, actor, id, period)?;
    if c.class.academic_year_id != *year {
        return Err(Error::Forbidden);
    }
    let mut sheets = repo
        .evaluations(std::slice::from_ref(&c.class.id))?
        .into_iter()
        .filter(|s| s.class_subject_id == *id && s.period_id == period)
        .map(|s| (s, 0))
        .collect::<Vec<_>>();
    for batch in sheets.chunks_mut(SHEETS_PER_BATCH) {
        let ids = batch.iter().map(|(s, _)| s.id.clone()).collect::<Vec<_>>();
        let mut counts = BTreeMap::new();
        for mark in repo.assessment_results(&ids)? {
            if mark.complete() {
                *counts.entry(mark.assessment_id).or_default() += 1;
            }
        }
        for (sheet, count) in batch {
            *count = counts.remove(&sheet.id).unwrap_or_default();
        }
    }
    let total = if sheets.is_empty() {
        0
    } else {
        repo.occupancy(&c.class.id)?
    };
    Ok(Evaluations {
        class: c.class.id,
        name: c.subject_name,
        total,
        sheets,
    })
}
pub struct Editor {
    pub sheets: Vec<Sheet>,
    pub program: Program,
    pub size: u32,
    pub marks: Vec<(String, usize, Vec<Mark>)>,
}
pub fn editor(
    repo: &impl Assessments,
    actor: &Actor,
    id: &ClassId,
    period: &str,
) -> Result<Editor> {
    let class = repo.class(id)?;
    if class.school_id != actor.profile().school_id
        || actor.year().is_some_and(|y| *y != class.academic_year_id)
        || !repo.periods()?.iter().any(|p| {
            p.id == period
                && p.academic_year_id == class.academic_year_id
                && p.school_id == class.school_id
        })
    {
        return Err(Error::Forbidden);
    }
    let mut program = repo.program(Some(&class.academic_year_id))?;
    program.offerings.retain(|o| {
        o.class_group_id == *id
            && VISIBLE
                .iter()
                .any(|k| actor.assessment_access(k, &class, o, None))
    });
    if program.offerings.is_empty() && !VISIBLE.iter().any(|k| actor.class_access(k, &class)) {
        return Err(Error::Forbidden);
    }
    program
        .subjects
        .retain(|s| program.offerings.iter().any(|o| o.subject_id == s.id));
    let mut sheets = vec![];
    let mut readable = vec![];
    for row in repo.evaluations(std::slice::from_ref(id))? {
        if row.period_id != period {
            continue;
        }
        let Some(o) = program
            .offerings
            .iter()
            .find(|s| s.id == row.class_subject_id)
        else {
            continue;
        };
        if actor.assessment_access(READ, &class, o, Some(&row)) {
            readable.push(sheets.len());
        }
        sheets.push(row)
    }
    let mut marks = Vec::with_capacity(readable.len());
    for batch in readable.chunks(SHEETS_PER_BATCH) {
        let ids = batch
            .iter()
            .map(|&i| sheets[i].id.clone())
            .collect::<Vec<_>>();
        let mut grouped = ids
            .iter()
            .map(|id| (id.as_str(), Vec::new()))
            .collect::<BTreeMap<_, _>>();
        for mark in repo.assessment_results(&ids)? {
            if let Some(results) = grouped.get_mut(mark.assessment_id.as_str()) {
                results.push(mark);
            }
        }
        for &i in batch {
            let row = &sheets[i];
            let results = grouped.remove(row.id.as_str()).unwrap_or_default();
            let count = roster_with_marks(repo, row, &results)?.len();
            marks.push((row.id.clone(), count, results));
        }
    }
    Ok(Editor {
        sheets,
        program,
        size: repo.occupancy(id)?,
        marks,
    })
}
pub struct Standing {
    pub student: Student,
    pub average: Option<f64>,
    pub calculation: Option<Calculation>,
    pub results: Vec<Mark>,
}
pub struct Summary {
    pub students: Vec<Standing>,
    pub class: ClassId,
    pub complete: bool,
    pub ready: bool,
    pub sheets: Vec<Sheet>,
    pub ranks: BTreeMap<String, (usize, usize)>,
    pub standings: BTreeMap<String, (usize, usize)>,
}
pub fn summary(
    repo: &impl Assessments,
    actor: &Actor,
    offer: &OfferingId,
    period: &str,
    now: Instant,
) -> Result<Summary> {
    let c = teaching(repo, actor, offer, period)?;
    let sheets = repo
        .evaluations(std::slice::from_ref(&c.class.id))?
        .into_iter()
        .filter(|s| {
            s.class_subject_id == *offer
                && s.period_id == period
                && s.marks_status == Stage::Submitted
        })
        .collect::<Vec<_>>();
    let results =
        repo.assessment_results(&sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>())?;
    let ranks = {
        let indexed = MarksBySheet::new(&results);
        sheets.iter().flat_map(|s| indexed.rankings(s)).collect()
    };
    let mut ids = repo.participants(&c.class.id, now, Some(offer))?;
    let mut by_student = ids
        .iter()
        .cloned()
        .map(|id| (id, Vec::new()))
        .collect::<HashMap<_, _>>();
    for mark in results {
        #[cfg(feature = "query-cost")]
        profile::join();
        // Append former participants on first appearance, preserving stable name ties.
        if let Some(rows) = by_student.get_mut(&mark.student_id) {
            rows.push(mark);
        } else {
            ids.push(mark.student_id.clone());
            by_student.insert(mark.student_id.clone(), vec![mark]);
        }
    }
    let by_id = sheets
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect::<HashMap<_, _>>();
    let mut members = repo.students(&ids)?;
    members.sort_by(|a, b| {
        a.last_name
            .cmp(&b.last_name)
            .then(a.first_name.cmp(&b.first_name))
    });
    let policy = c.policy.as_ref();
    let mut students = vec![];
    let mut scores = vec![];
    for student in members {
        let rows = by_student.remove(&student.id).unwrap_or_default();
        let pairs = rows
            .iter()
            .filter_map(|r| {
                #[cfg(feature = "query-cost")]
                profile::sheet();
                Some((*by_id.get(r.assessment_id.as_str())?, r))
            })
            .collect::<Vec<_>>();
        let average = average(&pairs, policy);
        if let Some(value) = average {
            scores.push((
                student.id.to_string(),
                round(value, policy.map(|p| &p.scale)),
            ))
        }
        let calculation = average
            .zip(policy)
            .map(|(v, p)| Calculation::describe(v, p))
            .transpose()?;
        students.push(Standing {
            student,
            results: rows,
            average,
            calculation,
        });
    }
    Ok(Summary {
        complete: students.len() == ids.len(),
        ready: policy.is_none_or(|p| p.status.as_deref() == Some("completed")),
        class: c.class.id,
        students,
        sheets,
        ranks,
        standings: competition(scores),
    })
}
pub fn period_marks(
    repo: &impl Assessments,
    actor: &Actor,
    id: &OfferingId,
    period: &str,
) -> Result<Vec<Mark>> {
    Context::load(repo, actor, id, period)?;
    let ids = sheets(repo, actor)?
        .into_iter()
        .filter(|s| s.class_subject_id == *id && s.period_id == period)
        .map(|s| s.id)
        .collect::<HashSet<_>>();
    Ok(marks(repo, actor)?
        .into_iter()
        .filter(|m| ids.contains(&m.assessment_id))
        .collect())
}
pub struct FamilyMark {
    pub mark: Mark,
    pub maximum: f64,
    pub rank: Option<(usize, usize)>,
}
pub fn child_result(
    repo: &impl Assessments,
    actor: &Actor,
    student: &StudentId,
    id: &str,
) -> Result<Option<FamilyMark>> {
    actor.require_guardian()?;
    if actor.require_child(student).is_err() {
        return Ok(None);
    }
    let Some(row) = sheets(repo, actor)?
        .into_iter()
        .find(|s| s.id == id && s.marks_status == Stage::Submitted)
    else {
        return Ok(None);
    };
    let results = repo.assessment_results(std::slice::from_ref(&row.id))?;
    let ranks = rankings(&row, &results);
    Ok(results
        .into_iter()
        .find(|m| m.student_id == *student)
        .map(|mark| FamilyMark {
            rank: ranks.get(&mark.id).copied(),
            mark,
            maximum: row.max_score,
        }))
}
