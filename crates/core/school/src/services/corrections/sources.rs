use super::*;

pub(crate) fn can_review(actor: &Actor, class: &Class, workflow: &str) -> bool {
    let permission = match workflow {
        "report_comments" => "REPORT_CARD_REVIEW_COMMENTS",
        "logbook" => "CLASS_LOGBOOK_VALIDATE",
        "discipline" => "DISCIPLINE_VALIDATE",
        "attendance" => "ATTENDANCE_VALIDATE",
        _ => return false,
    };
    actor.profile().kind == Kind::Staff
        && actor.year().is_none_or(|y| *y == class.academic_year_id)
        && actor.class_access(permission, class)
}
pub(super) fn can_publish(actor: &Actor, class: &Class, workflow: &str) -> bool {
    workflow == "report_comments"
        && actor.profile().kind == Kind::Staff
        && actor.year().is_none_or(|y| *y == class.academic_year_id)
        && actor.class_access("REPORT_CARD_PUBLISH", class)
}
pub(super) fn can_read(actor: &Actor, class: &Class, workflow: &str) -> bool {
    can_review(actor, class, workflow) || can_publish(actor, class, workflow)
}
pub(super) struct ReportSource {
    pub(super) version: u32,
    pub(super) class: Class,
    pub(super) record: results::Report,
    pub(super) before: ReportProposal,
}
pub(super) enum Source {
    Report(Box<ReportSource>),
    Book(Box<books::Target>),
    Incident(Box<crate::services::school_life::incidents::Target>),
    Mark(Box<MarkSource>),
}
impl Source {
    pub(super) fn load(
        repo: &impl Corrections,
        actor: &Actor,
        proposal: &Proposal,
        review: bool,
    ) -> Result<Self> {
        match proposal {
            Proposal::Report(p) => {
                let record = repo.visible_report(repo.comment_record(&p.target_id)?)?;
                let version = repo
                    .feedback(&p.target_id, false)?
                    .map_or(record.version, |snapshot| {
                        snapshot.version.max(record.version)
                    });
                let class = repo.class(&record.class_group_id)?;
                if class.school_id != actor.profile().school_id
                    || record.academic_year_id != class.academic_year_id
                    || actor.year().is_some_and(|y| *y != record.academic_year_id)
                {
                    return Err(Error::Forbidden);
                }
                let allow = |s: Option<&results::Section>| {
                    review || actor.report_comment(&class, &record.student_id, s)
                };
                if !review
                    && !actor.report_access("REPORT_CARD_COMMENT", &class, &record.student_id)
                {
                    return Err(Error::Forbidden);
                }
                let before = p.original(&record, allow)?;
                Ok(Self::Report(Box::new(ReportSource {
                    version,
                    record,
                    class,
                    before,
                })))
            }
            Proposal::Incident(p) => Ok(Self::Incident(Box::new(
                crate::services::school_life::incidents::Target::load(repo, actor, p, review)?,
            ))),
            Proposal::Logbook(p) => Ok(Self::Book(Box::new(books::target(
                repo,
                actor,
                &p.target_id,
                (!review).then_some(p),
            )?))),
            Proposal::Attendance(p) => Ok(Self::Mark(Box::new(MarkSource::load(
                repo,
                actor,
                &p.target_id,
                review,
            )?))),
        }
    }
    pub(super) fn class(&self) -> &Class {
        match self {
            Self::Report(t) => &t.class,
            Self::Book(t) => &t.class,
            Self::Incident(t) => &t.class,
            Self::Mark(t) => &t.class,
        }
    }
    pub(super) fn students(&self) -> Vec<StudentId> {
        match self {
            Self::Report(t) => vec![t.record.student_id.clone()],
            Self::Book(_) => vec![],
            Self::Incident(t) => t.snapshot.official().student_ids,
            Self::Mark(t) => vec![t.record.entry.student_id.clone()],
        }
    }
    pub(super) fn version(&self) -> u32 {
        match self {
            Self::Report(t) => t.version,
            Self::Book(t) => t.version(),
            Self::Incident(t) => t.state.version,
            Self::Mark(t) => t.history.len() as u32,
        }
    }
    pub(super) fn locked(&self) -> bool {
        match self {
            Self::Report(t) => t.record.published(),
            Self::Book(t) => t.locked(),
            Self::Incident(t) => t.locked(),
            Self::Mark(_) => true,
        }
    }
    pub(super) fn normalize(&self, p: &mut Proposal) -> Result<()> {
        if let (Self::Book(t), Proposal::Logbook(p)) = (self, p) {
            p.normalize(&t.entries)?
        }
        Ok(())
    }
    pub(super) fn consequences(&self, p: &Proposal) -> Vec<String> {
        if matches!(self, Self::Report(_)) {
            return vec!["replace_published_report".into()];
        }
        if let Self::Incident(t) = self
            && t.snapshot.has_outcomes()
        {
            return vec!["review_discipline_outcomes".into()];
        }
        if let (Self::Mark(t), Proposal::Attendance(p)) = (self, p)
            && t.record.justification_status != "none"
            && t.record.entry.status != p.status
        {
            return vec!["supersede_attendance_justification".into()];
        }
        vec![]
    }
    pub(super) fn official(&self) -> Proposal {
        match self {
            Self::Report(t) => Proposal::Report(t.before.clone()),
            Self::Book(t) => Proposal::Logbook(t.official()),
            Self::Incident(t) => Proposal::Incident(t.snapshot.official()),
            Self::Mark(t) => Proposal::Attendance(AttendanceProposal {
                workflow: "attendance".into(),
                target_id: t.record.id.clone(),
                status: t.record.entry.status,
                notes: t.record.entry.notes.clone(),
                teacher_explanation: t.payload().teacher_explanation,
            }),
        }
    }
    pub(super) fn snapshot(&self) -> Snapshot {
        match self {
            Self::Report(t) => Snapshot::Report(Box::new(t.record.clone())),
            Self::Book(t) => Snapshot::Book(t.official()),
            Self::Incident(t) => Snapshot::Incident(Box::new(t.snapshot.clone())),
            Self::Mark(t) => Snapshot::Mark(Box::new(t.record.clone())),
        }
    }
    pub(super) fn apply(
        self,
        repo: &impl Corrections,
        actor: &Actor,
        proposal: &Proposal,
        now: Instant,
    ) -> Result<()> {
        let p = actor.profile();
        match (self, proposal) {
            (Self::Incident(t), Proposal::Incident(next)) => {
                t.apply(repo, p, next, now).map(|_| ())
            }
            (Self::Book(t), Proposal::Logbook(next)) => {
                let links = repo.chapter_links(std::slice::from_ref(&t.offering.id))?;
                if next
                    .progress
                    .iter()
                    .any(|item| !links.iter().any(|l| l.id == item.matter_id))
                {
                    return Err(Error::Forbidden);
                }
                let before = t.official();
                t.apply(repo, p, next, now)?;
                let state = logbook::State::next(
                    t.state,
                    p,
                    now,
                    t.lesson.id,
                    logbook::Payload::Save {
                        before,
                        proposal: next.clone(),
                    },
                    "correction_approved",
                    true,
                );
                repo.store_state(&state)
            }
            (Self::Mark(mut t), Proposal::Attendance(next)) => {
                let payload = MarkPayload {
                    before: Some(t.record.clone()),
                    proposal: Some(next.clone()),
                    teacher_explanation: next.teacher_explanation.clone(),
                    ..Default::default()
                };
                t.record
                    .correct(next.status, next.notes.clone(), &p.actor_id, now);
                t.apply(repo, p, "correction_approved", payload, now)?;
                Ok(())
            }
            _ => Err(Error::Forbidden),
        }
    }
}
pub(super) fn load(
    repo: &impl Corrections,
    p: &Profile,
    id: &str,
) -> Result<(Correction, Snapshot)> {
    repo.correction(id)?
        .filter(|(r, _)| {
            r.school_id == p.school_id
                && r.workflow == r.proposal.workflow()
                && r.target_id == r.proposal.id()
        })
        .ok_or(Error::Forbidden)
}
pub(super) fn unchanged() -> Error {
    Error::Conflict(
        "CORRECTION_UNCHANGED",
        "The proposed values are unchanged".into(),
    )
}
pub(super) fn pending(repo: &impl Corrections, workflow: &str, id: &str) -> Result<bool> {
    Ok(repo.corrections_for(workflow, id)?.iter().any(|row| {
        matches!(
            row.status.as_str(),
            "pending" | "approved_pending_publication"
        )
    }))
}
