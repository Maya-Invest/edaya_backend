use super::*;

pub fn submit(
    repo: &impl Corrections,
    actor: &Actor,
    mut cmd: Request,
    revise: bool,
    now: Instant,
) -> Result<Correction> {
    cmd.clean(revise)?;
    let p = actor.profile();
    let previous = if let Some(id) = &cmd.correction_id {
        let (row, _) = load(repo, p, id)?;
        if row.author_subject_id != p.subject_id
            || row.target_id != cmd.proposal.id()
            || row.workflow != cmd.proposal.workflow()
        {
            return Err(Error::Forbidden);
        }
        Some(row)
    } else {
        None
    };
    let source = Source::load(repo, actor, &cmd.proposal, false)?;
    let key = Command::Submit(&cmd);
    if let Some(saved) = repo.correction_receipt(p, key)? {
        return Ok(saved);
    }
    let mut proposal = cmd.proposal.clone();
    source.normalize(&mut proposal)?;
    let before = source.official();
    let row = if let Some(mut row) = previous {
        if row.workflow == "report_comments"
            && matches!(
                row.status.as_str(),
                "pending" | "approved_pending_publication"
            )
            && row.version == cmd.expected_version
        {
            row.base_version = source.version();
        } else {
            row.pending(cmd.expected_version)?;
        }
        if row.workflow != "report_comments"
            && (row.base_version != source.version() || row.before != before)
        {
            return Err(Error::Conflict(
                "CORRECTION_SOURCE_CHANGED",
                "The official record changed".into(),
            ));
        }
        if before == proposal {
            return Err(unchanged());
        }
        row.revise(proposal, cmd.reason.clone(), now)?;
        row.before = before;
        row
    } else {
        if matches!(&source, Source::Report(_)) && repo.publication_pending(proposal.id())? {
            return Err(assessments::conflict(
                "REPORT_REVISION_PENDING",
                "Wait for the revised report document before requesting another correction",
            ));
        }
        if !source.locked() {
            return Err(Error::Conflict(
                "CORRECTION_NOT_REQUIRED",
                "Save this entry directly until it is submitted or validated".into(),
            ));
        }
        if source.version() != cmd.expected_version {
            return Err(Error::Conflict(
                "CORRECTION_SOURCE_CHANGED",
                "The record changed; reload before requesting a correction".into(),
            ));
        }
        if before == proposal {
            return Err(unchanged());
        }
        if pending(repo, proposal.workflow(), proposal.id())? {
            return Err(Error::Conflict(
                "CORRECTION_PENDING",
                "Revise or withdraw the existing pending request".into(),
            ));
        }
        Correction {
            period_id: match &source {
                Source::Report(t) => Some(t.record.period_id.clone()),
                _ => None,
            },
            document_issuance_id: None,
            id: repo.generate_id(),
            school_id: p.school_id.clone(),
            workflow: proposal.workflow().into(),
            target_id: proposal.id().into(),
            class_group_id: source.class().id.clone(),
            student_ids: source.students(),
            status: "pending".into(),
            version: 0,
            base_version: source.version(),
            author_subject_id: p.subject_id.clone(),
            reason: cmd.reason.clone(),
            consequences: source.consequences(&proposal),
            before,
            proposal,
            created_at: now,
            decided_at: None,
            decided_by: None,
            rejection_reason: None,
            revisions: vec![],
        }
    };
    repo.save_correction(&row, &source.snapshot())?;
    repo.correction_commit(p, key, &row, now)?;
    Ok(row)
}
pub fn decide(
    repo: &impl crate::ports::documents::Documents,
    actor: &Actor,
    mut cmd: Decide,
    action: Action,
    now: Instant,
) -> Result<Correction> {
    cmd.clean(action)?;
    let p = actor.profile();
    let (mut row, snapshot) = load(repo, p, &cmd.correction_id)?;
    let author = p.subject_id == row.author_subject_id;
    if action == Action::Withdraw {
        if !author {
            return Err(Error::Forbidden);
        }
        Source::load(repo, actor, &row.proposal, false)?;
    } else if action == Action::Publish {
        if !can_publish(actor, &repo.class(&row.class_group_id)?, &row.workflow) {
            return Err(Error::Forbidden);
        }
    } else if author || !can_review(actor, &repo.class(&row.class_group_id)?, &row.workflow) {
        return Err(Error::Forbidden);
    }
    let key = Command::Decide(action, &cmd);
    if let Some(saved) = repo.correction_receipt(p, key)? {
        return Ok(saved);
    }
    let waiting = row.status == "approved_pending_publication";
    if row.version != cmd.expected_version
        || match action {
            Action::Publish => !waiting,
            Action::Approve => row.status != "pending",
            _ => row.status != "pending" && !waiting,
        }
    {
        return Err(assessments::conflict(
            "CORRECTION_VERSION_CONFLICT",
            "The correction changed; reload it",
        ));
    }
    if matches!(action, Action::Approve | Action::Publish) {
        let source = Source::load(repo, actor, &row.proposal, true)?;
        if source.version() != row.base_version
            || source.official() != row.before
            || source.snapshot() != snapshot
            || source.class().id != row.class_group_id
        {
            return Err(Error::Conflict(
                "CORRECTION_SOURCE_CHANGED",
                "The official record or staff decision changed; request a fresh correction".into(),
            ));
        }
        if row.workflow == "logbook" && row.proposal == row.before {
            return Err(unchanged());
        }
        if row
            .consequences
            .iter()
            .any(|c| c != "review_discipline_outcomes")
            && action != Action::Publish
            && !cmd.confirm_consequences
        {
            return Err(Error::Conflict(
                "CORRECTION_CONFIRM_CONSEQUENCES",
                "Confirm the displayed justification or document consequence".into(),
            ));
        }
        if let (Source::Report(target), Proposal::Report(change)) = (&source, &row.proposal) {
            if action == Action::Publish {
                let mut record = target.record.clone();
                record.version = target.version;
                change.replace(&mut record)?;
                let issuance = repo.generate_id();
                repo.request_replacement(&record, &issuance, now)?;
                crate::services::documents::queue_report(
                    repo,
                    p,
                    &record,
                    Some(issuance.clone()),
                    now,
                )?;
                row.document_issuance_id = Some(issuance)
            }
        } else {
            source.apply(repo, actor, &row.proposal, now)?;
        }
    }
    row.decide(action, p.subject_id.clone(), cmd.reason.clone(), now)?;
    repo.save_correction(&row, &snapshot)?;
    repo.correction_commit(p, key, &row, now)?;
    Ok(row)
}
