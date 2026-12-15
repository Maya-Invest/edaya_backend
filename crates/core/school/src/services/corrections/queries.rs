use super::*;
use crate::domain::{
    reporting::results,
    school_life::{incidents, logbook},
};

pub enum Receipt {
    Logbook(logbook::Save),
    Correction(Request, bool),
}
pub struct Context {
    pub teacher: String,
    pub class_name: String,
    pub students: Vec<(StudentId, String)>,
}
pub(super) struct Names {
    teachers: BTreeMap<String, String>,
    students: BTreeMap<String, String>,
}
impl Names {
    pub(super) fn load(
        repo: &impl Corrections,
        school: &SchoolId,
        students: &[StudentId],
    ) -> Result<Self> {
        let mut t = BTreeMap::new();
        for member in repo
            .members()?
            .into_iter()
            .filter(|s| s.school_id == *school)
        {
            if let Some(id) = member.subject_id {
                t.insert(
                    id.to_string(),
                    format!("{} {}", member.first_name, member.last_name),
                );
            }
        }
        for teacher in repo
            .teachers(None)?
            .into_iter()
            .filter(|s| s.school_id == *school)
        {
            if let Some(id) = teacher.subject_id {
                t.insert(
                    id.to_string(),
                    format!("{} {}", teacher.first_name, teacher.last_name),
                );
            }
        }
        let students = repo
            .students(students)?
            .into_iter()
            .filter(|s| s.school_id == *school)
            .map(|s| {
                (
                    s.id.to_string(),
                    format!("{} {}", s.first_name, s.last_name),
                )
            })
            .collect();
        Ok(Self {
            teachers: t,
            students,
        })
    }
    pub(super) fn context(
        &self,
        author: &SubjectId,
        class: &Class,
        students: &[StudentId],
    ) -> Context {
        Context {
            class_name: class.name.clone(),
            teacher: self
                .teachers
                .get(author.as_str())
                .cloned()
                .unwrap_or_default(),
            students: students
                .iter()
                .filter_map(|id| Some((id.clone(), self.students.get(id.as_str())?.clone())))
                .collect(),
        }
    }
}
pub enum Events {
    Report(Vec<FeedbackEvent>),
    Book(Vec<logbook::History>),
    Attendance(Vec<MarkEvent>),
    Incident(Vec<incidents::Event>),
}
pub struct Eligibility {
    pub context: Context,
    pub version: u32,
    pub locked: bool,
    pub official: Proposal,
    pub delivered: Option<bool>,
    pub historical: Option<Vec<logbook::Entry>>,
    pub history: Events,
    pub corrections: Vec<Correction>,
    pub consequences: Vec<String>,
}
pub fn eligibility(
    repo: &impl Corrections,
    actor: &Actor,
    mut input: Proposal,
    legacy: Option<Receipt>,
) -> Result<Eligibility> {
    input.clean()?;
    let source = Source::load(repo, actor, &input, false)?;
    let p = actor.profile();
    let delivered = match legacy {
        None => None,
        Some(Receipt::Logbook(mut cmd))
            if input.workflow() == "logbook" && cmd.proposal.target_id.as_str() == input.id() =>
        {
            request_id(&mut cmd.request_id)?;
            cmd.proposal.clean()?;
            Some(
                repo.logbook_replay(p, crate::ports::school_life::LogbookCommand::Save(&cmd))?
                    .is_some(),
            )
        }
        Some(Receipt::Correction(mut cmd, revise))
            if input.workflow() == "logbook"
                && cmd.proposal.workflow() == "logbook"
                && cmd.proposal.id() == input.id() =>
        {
            cmd.clean(revise)?;
            Some(repo.correction_receipt(p, Command::Submit(&cmd))?.is_some())
        }
        _ => return Err(Error::Forbidden),
    };
    let students = source.students();
    let context = Names::load(repo, &p.school_id, &students)?.context(
        &p.subject_id,
        source.class(),
        &students,
    );
    let mut corrections = repo.corrections_for(input.workflow(), input.id())?;
    if input.workflow() == "report_comments" && p.kind == Kind::Teacher {
        corrections.retain(|r| {
            r.author_subject_id == p.subject_id
                && matches!(
                    r.status.as_str(),
                    "pending" | "approved_pending_publication"
                )
                && Source::load(repo, actor, &r.proposal, false).is_ok()
        });
        for r in &mut corrections {
            r.revisions.clear()
        }
    }
    let version = source.version();
    let locked = source.locked();
    let official = source.official();
    let consequences = source.consequences(&input);
    let (historical, history) = match source {
        Source::Book(t) => (
            Some(
                t.entries
                    .into_iter()
                    .filter(|e| e.completed.is_none())
                    .collect(),
            ),
            Events::Book(t.state.map(|s| s.history).unwrap_or_default()),
        ),
        Source::Report(_) => (None, Events::Attendance(vec![])),
        Source::Mark(t) => (None, Events::Attendance(t.history)),
        Source::Incident(t) => (None, Events::Incident(t.state.history)),
    };
    Ok(Eligibility {
        context,
        corrections,
        version,
        locked,
        official,
        consequences,
        delivered,
        historical,
        history,
    })
}
pub struct Detail {
    pub document: Option<documents::Projection>,
    pub context: Context,
    pub row: Correction,
    pub history: Events,
    pub snapshot: Snapshot,
    pub fields: BTreeMap<String, String>,
    pub review: bool,
    pub reject: bool,
    pub publish: bool,
    pub hide_snapshot: bool,
    pub withdraw: bool,
}
pub fn detail(
    repo: &impl crate::ports::documents::Documents,
    actor: &Actor,
    id: &str,
) -> Result<Detail> {
    let p = actor.profile();
    let (mut row, snapshot) = load(repo, p, id)?;
    let hide_snapshot = p.kind == Kind::Teacher && row.workflow == "report_comments";
    if hide_snapshot {
        if row.author_subject_id != p.subject_id
            || !matches!(
                row.status.as_str(),
                "pending" | "approved_pending_publication"
            )
        {
            return Err(Error::Forbidden);
        }
        row.revisions.clear()
    }
    let class = repo.class(&row.class_group_id)?;
    let author = row.author_subject_id == p.subject_id;
    if author {
        Source::load(repo, actor, &row.proposal, false)?;
    } else if !can_read(actor, &class, &row.workflow) {
        return Err(Error::Forbidden);
    }
    let mut ids = row.student_ids.clone();
    if let Proposal::Incident(proposal) = &row.proposal {
        for id in &proposal.student_ids {
            if !ids.contains(id) {
                ids.push(id.clone())
            }
        }
    }
    let context =
        Names::load(repo, &p.school_id, &ids)?.context(&row.author_subject_id, &class, &ids);
    let document = if hide_snapshot {
        None
    } else if let Some(id) = &row.document_issuance_id {
        repo.packet(id)?.map(|v| v.projection)
    } else {
        None
    };
    let mut fields = BTreeMap::new();
    let history = match (&row.before, &row.proposal) {
        (Proposal::Report(_), Proposal::Report(_)) => {
            let report = repo.comment_record(&row.target_id)?;
            for s in results::Section::flat(&report.section_results) {
                fields.insert(s.section_id.clone(), s.name.clone());
            }
            row.document_issuance_id = None;
            Events::Report(if hide_snapshot {
                vec![]
            } else {
                repo.feedback_history(&row.target_id)?
            })
        }
        (Proposal::Incident(_), Proposal::Incident(_)) => Events::Incident(
            repo.incident_state(&row.target_id)?
                .map(|s| s.history)
                .unwrap_or_default(),
        ),
        (Proposal::Logbook(old), Proposal::Logbook(new)) => {
            for item in old.progress.iter().chain(&new.progress) {
                if let Some(link) = repo.chapter_link(&item.matter_id)?
                    && let Some(chapter) = repo.chapter(&link.subject_matter_id)?
                {
                    fields.insert(item.matter_id.clone(), chapter.name);
                }
            }
            Events::Book(
                repo.logbook_state(&old.target_id)?
                    .map(|s| s.history)
                    .unwrap_or_default(),
            )
        }
        (Proposal::Attendance(_), Proposal::Attendance(_)) => {
            Events::Attendance(repo.mark_history(&row.target_id)?)
        }
        _ => return Err(Error::Storage),
    };
    let active = row.status == "pending";
    let waiting = row.status == "approved_pending_publication";
    let review = !author && can_review(actor, &class, &row.workflow);
    Ok(Detail {
        document,
        hide_snapshot,
        publish: waiting && can_publish(actor, &class, &row.workflow),
        reject: (active || waiting) && review,
        context,
        row,
        snapshot,
        fields,
        history,
        review: active && review,
        withdraw: (active || waiting) && author,
    })
}
#[derive(Default)]
pub struct Queue {
    pub items: Vec<(QueueRequest, Context)>,
    pub classes: BTreeMap<String, String>,
    pub teachers: BTreeMap<String, String>,
    pub students: BTreeMap<String, String>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
}
pub fn list(
    repo: &impl crate::ports::documents::Documents,
    actor: &Actor,
    q: Search,
) -> Result<Queue> {
    let school = &actor.profile().school_id;
    actor.require_staff(school)?;
    let classes = repo.classes()?;
    let mut rows = vec![];
    let mut queue = Queue {
        offset: q.offset.unwrap_or(0),
        limit: q.limit.unwrap_or(25),
        ..Default::default()
    };
    let status = q.status.as_deref().unwrap_or("pending");
    if !matches!(
        status,
        "pending"
            | "approved"
            | "rejected"
            | "withdrawn"
            | "approved_pending_publication"
            | "published"
    ) || q.workflow.as_deref().is_some_and(|w| {
        !matches!(
            w,
            "attendance" | "grades" | "logbook" | "discipline" | "report_comments"
        )
    }) || !(1..=100).contains(&queue.limit)
    {
        return Err(Error::Invalid("Invalid correction filters"));
    }
    for workflow in ["attendance", "logbook", "discipline", "report_comments"] {
        if q.workflow.as_ref().is_some_and(|s| s != workflow) {
            continue;
        }
        let ids = classes
            .iter()
            .filter(|c| can_read(actor, c, workflow))
            .map(|c| c.id.clone())
            .collect::<Vec<_>>();
        for mut r in repo.review_queue(workflow, &ids)? {
            if r.school_id != *school || r.workflow != workflow || !ids.contains(&r.class_group_id)
            {
                return Err(Error::Forbidden);
            }
            r.document_issuance_id = None;
            rows.push(QueueRequest::Teacher(Box::new(r)));
        }
    }
    if q.workflow.as_deref().is_none_or(|w| w == "grades") {
        rows.extend(grades::requests(repo, actor)?);
    }
    rows.sort_by(|a, b| {
        let (a, b) = (a.summary(), b.summary());
        a.created_at.cmp(&b.created_at).then(a.id.cmp(b.id))
    });
    let students = rows
        .iter()
        .flat_map(|r| r.summary().student_ids.iter().cloned())
        .collect::<Vec<_>>();
    let labels = Names::load(repo, school, &students)?;
    let search = q.search.unwrap_or_default().to_lowercase();
    for request in rows {
        let row = request.summary();
        let class = classes
            .iter()
            .find(|c| &c.id == row.class_group_id && &c.school_id == school)
            .ok_or(Error::Forbidden)?;
        let context = labels.context(row.author_subject_id, class, row.student_ids);
        queue
            .classes
            .insert(row.class_group_id.to_string(), context.class_name.clone());
        queue
            .teachers
            .insert(row.author_subject_id.to_string(), context.teacher.clone());
        for (id, name) in &context.students {
            queue.students.insert(id.to_string(), name.clone());
        }
        if row.status != status
            || q.period_id
                .as_ref()
                .is_some_and(|period| Some(period) != row.period_id)
            || q.class_group_id
                .as_ref()
                .is_some_and(|id| id != row.class_group_id)
            || q.teacher_subject_id
                .as_ref()
                .is_some_and(|id| id != row.author_subject_id)
            || q.student_id
                .as_ref()
                .is_some_and(|id| !row.student_ids.contains(id))
            || q.from.is_some_and(|at| row.created_at < at)
            || q.to.is_some_and(|at| row.created_at > at)
        {
            continue;
        }
        if !search.is_empty()
            && ![row.reason, row.title, &context.class_name, &context.teacher]
                .into_iter()
                .chain(context.students.iter().map(|(_, name)| name.as_str()))
                .any(|value| value.to_lowercase().contains(&search))
        {
            continue;
        }
        if queue.total >= queue.offset && queue.items.len() < queue.limit {
            queue.items.push((request, context));
        }
        queue.total += 1;
    }
    Ok(queue)
}
