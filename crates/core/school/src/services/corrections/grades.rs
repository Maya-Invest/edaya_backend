//! Grade corrections have a separate audit trail and command model. Join the
//! two review streams before filtering or paginating the staff inbox.
use super::queries::Names;
use super::*;
use crate::domain::assessments::{Correction as GradeCorrection, Sheet};
use crate::ports::assessments::Assessments;
use crate::services::assessments;

pub struct GradeRequest {
    pub row: GradeCorrection,
    pub class_group_id: ClassId,
    pub period_id: String,
    pub title: String,
    pub student_ids: Vec<StudentId>,
}

impl GradeRequest {
    fn new(row: GradeCorrection, sheet: &Sheet) -> Self {
        let student_ids = row.changes.iter().map(|c| c.student_id.clone()).collect();
        Self {
            row,
            class_group_id: sheet.class_group_id.clone(),
            period_id: sheet.period_id.clone(),
            title: sheet.title.clone(),
            student_ids,
        }
    }
}

pub struct GradeDetail {
    pub request: GradeRequest,
    pub context: Context,
    pub actions: assessments::Permissions,
}

pub fn grade_detail(
    repo: &impl crate::ports::documents::Documents,
    actor: &Actor,
    id: &str,
) -> Result<Option<GradeDetail>> {
    let Some(row) = repo.grade_correction(id)? else {
        return Ok(None);
    };
    let school = &actor.profile().school_id;
    actor.require_staff(school)?;
    if row.school_id != *school {
        return Err(Error::Forbidden);
    }
    let sheet = assessments::accessible(repo, actor, &["GRADE_VALIDATE"])?
        .into_iter()
        .find(|s| s.id == row.assessment_id)
        .ok_or(Error::Forbidden)?;
    let class = repo.class(&sheet.class_group_id)?;
    let request = GradeRequest::new(row, &sheet);
    let actions = assessments::correction_permissions(actor, &class, &request.row);
    let context = Names::load(repo, school, &request.student_ids)?.context(
        &request.row.author_subject_id,
        &class,
        &request.student_ids,
    );
    Ok(Some(GradeDetail {
        request,
        context,
        actions,
    }))
}

pub enum QueueRequest {
    Teacher(Box<Correction>),
    Grade(Box<GradeRequest>),
}

pub(super) struct Summary<'a> {
    pub id: &'a str,
    pub created_at: Instant,
    pub class_group_id: &'a ClassId,
    pub period_id: Option<&'a String>,
    pub student_ids: &'a [StudentId],
    pub author_subject_id: &'a SubjectId,
    pub status: &'a str,
    pub reason: &'a str,
    pub title: &'a str,
}

impl QueueRequest {
    pub(super) fn summary(&self) -> Summary<'_> {
        match self {
            Self::Teacher(r) => Summary {
                id: &r.id,
                created_at: r.created_at,
                class_group_id: &r.class_group_id,
                period_id: r.period_id.as_ref(),
                student_ids: &r.student_ids,
                author_subject_id: &r.author_subject_id,
                status: &r.status,
                reason: &r.reason,
                title: "",
            },
            Self::Grade(g) => Summary {
                id: &g.row.id,
                created_at: g.row.created_at,
                class_group_id: &g.class_group_id,
                period_id: Some(&g.period_id),
                student_ids: &g.student_ids,
                author_subject_id: &g.row.author_subject_id,
                status: &g.row.status,
                reason: &g.row.reason,
                title: &g.title,
            },
        }
    }
}

pub(super) fn requests(repo: &impl Assessments, actor: &Actor) -> Result<Vec<QueueRequest>> {
    if !actor
        .profile()
        .grants
        .iter()
        .any(|g| g.permission == "GRADE_VALIDATE")
    {
        return Ok(vec![]);
    }
    let sheets = assessments::accessible(repo, actor, &["GRADE_VALIDATE"])?;
    let keys = sheets.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let mut requests = vec![];
    for row in repo.grade_corrections(&keys)? {
        let sheet = sheets
            .iter()
            .find(|s| s.id == row.assessment_id)
            .ok_or(Error::Forbidden)?;
        if row.school_id != actor.profile().school_id {
            return Err(Error::Forbidden);
        }
        requests.push(QueueRequest::Grade(Box::new(GradeRequest::new(row, sheet))));
    }
    Ok(requests)
}
