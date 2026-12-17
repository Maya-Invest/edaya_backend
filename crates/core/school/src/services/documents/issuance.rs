use super::*;

pub fn issue(
    repo: &impl Documents,
    s: &Session,
    mut input: Issue,
    correct: bool,
    now: Instant,
) -> Result<Projection> {
    let p = s.actor.profile();
    if input.source_id.trim().is_empty() || input.request_id.trim().is_empty() {
        return Err(Error::Invalid("Invalid document request"));
    }
    let template = template(repo, &input.template_key)?;
    if matches!(p.kind, Kind::Guardian | Kind::Student) || !template.visible(p.kind) {
        return Err(Error::Forbidden);
    }
    let original = input.clone();
    let cmd = if correct {
        Action::Correct(&original)
    } else {
        Action::Request(&original)
    };
    let mut prior = if correct {
        let id = input
            .issuance_id
            .as_ref()
            .ok_or(Error::Invalid("Missing prior document"))?;
        let old = repo.packet(id)?.ok_or(Error::Forbidden)?;
        can_void(&s.actor, &old.projection)?;
        if !permitted(repo, &s.actor, &old.projection, false)? {
            return Err(Error::Forbidden);
        }
        Some(old)
    } else {
        None
    };
    let locale = input
        .locale
        .clone()
        .or_else(|| prior.as_ref().map(|v| v.projection.locale.clone()))
        .unwrap_or_else(|| "fr".into());
    if input.template_key == "teacher-timetable.v1" {
        if let Some(id) = &input.teacher_id {
            input.source_id = id.to_string()
        }
        if p.kind == Kind::Teacher && p.actor_id.as_str() != input.source_id {
            return Err(Error::Forbidden);
        }
    }
    if let Some(id) = repo.prior_issuance(p, cmd)? {
        let old = repo.packet(&id)?.ok_or(Error::Forbidden)?.projection;
        if !permitted(repo, &s.actor, &old, true)? {
            return Err(Error::Forbidden);
        }
        return Ok(old);
    }
    if prior
        .as_ref()
        .is_some_and(|r| !matches!(r.projection.status.as_str(), "ready" | "failed"))
    {
        return Err(conflict(
            "DOCUMENT_NOT_CORRECTABLE",
            "Only issued or failed documents can be corrected",
        ));
    }
    let row = prepare(
        repo,
        input,
        locale,
        p,
        Some(&s.actor),
        prior.as_ref().map(|v| v.projection.id.clone()),
        now,
    )?;
    let projection = row.projection.clone();

    if let Some(v) = &mut prior {
        v.projection.transition("superseded");
        v.projection.replaced_by_issuance_id = Some(projection.id.clone());
        repo.write_packet(v)?
    }
    repo.write_packet(&row)?;
    repo.journal(p, cmd, &projection.id, now)?;
    Ok(projection)
}
pub(super) fn prepare(
    repo: &impl Documents,
    mut input: Issue,
    locale: String,
    p: &Profile,
    manual: Option<&Actor>,
    previous: Option<String>,
    now: Instant,
) -> Result<Packet> {
    let template = template(repo, &input.template_key)?;
    let school = repo.school_info()?;
    input.locale = Some(locale.clone());
    let data = source(repo, &school, &mut input, now)?;
    if let Some(actor) = manual
        && let Some(book) = &data.facts.logbook
    {
        diary::authorize(repo, actor, data.class.as_ref(), book)?;
    }
    let id = input.id.clone().unwrap_or_else(|| repo.generate_id());
    if id.trim().is_empty() || repo.packet(&id)?.is_some() {
        return Err(changed());
    }
    let mut projection = Projection {
        id,
        template_key: template.template_key.clone(),
        template_version: template.template_version.clone(),
        title: template.title(&locale)?,
        locale,
        academic_year_id: data.year.id.clone(),
        source_type: template.source_type.clone(),
        source_id: input.source_id.clone(),
        source_version: data.version,
        student_id: data.student.as_ref().map(|v| v.id.clone()),
        class_group_id: data.class.as_ref().map(|v| v.id.clone()),
        number: None,
        status: "requested".into(),
        artifact_attachment_id: None,
        failure_code: None,
        replaces_issuance_id: previous,
        replaced_by_issuance_id: None,
        voided_at: None,
        void_reason: None,
        created_at: now,
        family_download: false,
    };
    if let Some(actor) = manual
        && projection.template_key == "annual-report-card.v1"
        && !annual::permitted(repo, actor, &projection, &data.facts, true)?
    {
        return Err(Error::Forbidden);
    }
    if let Some(actor) = manual
        && !permitted(repo, actor, &projection, true)?
    {
        return Err(Error::Forbidden);
    }
    if projection.source_version.is_empty() {
        return Err(missing());
    }
    let mut assets = assets(repo, &school, data.student.as_ref(), &input.template_key)?;
    bulletins::signatures(repo, &school, &data.facts, &mut assets)?;
    if let Some(kind) = &template.numbering_kind {
        projection.number = Some(number(
            kind,
            &data.year.name,
            repo.next_number(kind, &data.year.id)?,
        ))
    }
    let row = Packet {
        projection,
        facts: data.facts,
        assets,
        input,
        issuer: p.actor_id.clone(),
        attempt: 0,
        lease: None,
    };
    Ok(row)
}
pub(crate) fn restart(repo: &impl Documents, row: &mut Packet, now: Instant) -> Result<()> {
    let proj = &mut row.projection;
    if proj.status != "failed" {
        return Err(conflict(
            "DOCUMENT_NOT_RETRYABLE",
            "Only failed issuances can be retried",
        ));
    }
    let school = repo.school_info()?;
    let current = source(repo, &school, &mut row.input, now)?;
    if current.version != proj.source_version {
        return Err(changed());
    }
    repo.feedback_status(&proj.id, "requested")?;
    proj.transition("requested");
    row.lease = None;
    Ok(())
}
pub fn manage(
    repo: &impl Documents,
    s: &Session,
    q: Manage,
    retry: bool,
    now: Instant,
) -> Result<Projection> {
    if q.request_id.trim().is_empty() {
        return Err(Error::Invalid("Invalid request ID"));
    }
    let p = s.actor.profile();
    let cmd = if retry {
        Action::Retry(&q)
    } else {
        Action::Void(&q)
    };
    let mut row = repo.packet(&q.issuance_id)?.ok_or(Error::Forbidden)?;
    if !permitted(repo, &s.actor, &row.projection, retry)?
        || matches!(p.kind, Kind::Guardian | Kind::Student)
    {
        return Err(Error::Forbidden);
    }
    if !retry {
        can_void(&s.actor, &row.projection)?
    }
    if repo.prior_issuance(p, cmd)?.is_some() {
        return Ok(row.projection);
    }
    let proj = &mut row.projection;
    if retry {
        restart(repo, &mut row, now)?
    } else {
        if proj.status == "voided" {
            return Err(conflict(
                "DOCUMENT_NOT_VOIDABLE",
                "Document is already voided",
            ));
        }
        proj.void_reason = Some(
            q.reason
                .clone()
                .filter(|v| !v.trim().is_empty())
                .ok_or(Error::Invalid("Missing reason"))?,
        );
        proj.voided_at = Some(now);
        repo.feedback_status(&proj.id, "failed")?;
        proj.transition("voided")
    }
    row.lease = None;
    repo.write_packet(&row)?;
    repo.journal(p, cmd, &row.projection.id, now)?;
    Ok(row.projection)
}
pub fn claim(repo: &impl Documents, now: Instant) -> Result<Option<Work>> {
    let Some(mut row) = repo.next_job(now)? else {
        return Ok(None);
    };
    row.attempt += 1;
    row.lease = Some(now + chrono::Duration::seconds(60));
    row.projection.transition("rendering");
    repo.write_packet(&row)?;
    let file = row.artifact(repo.school_info()?.id, repo.generate_id(), now);
    repo.reserve_object(&file.storage_key, now + chrono::Duration::hours(2))?;
    Ok(Some(Work { packet: row, file }))
}
pub fn finish(
    repo: &impl crate::ports::notifications::Notifications,
    work: Work,
    result: std::result::Result<Attachment, &str>,
    now: Instant,
) -> Result<bool> {
    let mut packet = repo
        .packet(&work.packet.projection.id)?
        .ok_or(Error::Storage)?;
    if packet.attempt != work.packet.attempt || packet.projection.status != "rendering" {
        return Ok(false);
    }
    let r = &mut packet.projection;
    packet.lease = None;
    let outcome = match result {
        Ok(a) => {
            if a.id != work.file.id
                || a.owner_id != r.id
                || a.storage_key != work.file.storage_key
                || a.checksum.is_none()
                || a.size_bytes == 0
            {
                return Err(Error::Storage);
            }
            let current = source(repo, &repo.school_info()?, &mut packet.input, now);
            match current {
                Ok(data) if data.version == r.source_version => Ok(a),
                Err(Error::Storage) => return Err(Error::Storage),
                _ => Err("DOCUMENT_SOURCE_CHANGED"),
            }
        }
        Err(code) => Err(code),
    };
    match outcome {
        Ok(a) => {
            repo.bind_document(&a)?;
            r.transition("ready");
            r.artifact_attachment_id = Some(a.id)
        }
        Err(code) => {
            r.transition("failed");
            r.failure_code = Some(code.into())
        }
    }
    if repo.feedback_status(&r.id, &r.status)?
        && r.status == "ready"
        && let Some(id) = &r.replaces_issuance_id
        && let Some(mut prior) = repo.packet(id)?
        && prior.projection.status == "ready"
        && prior.projection.source_id == r.source_id
    {
        prior.projection.transition("superseded");
        prior.projection.replaced_by_issuance_id = Some(r.id.clone());
        repo.write_packet(&prior)?;
    }
    repo.write_packet(&packet)?;
    let ready = packet.projection.status == "ready";
    if ready {
        crate::services::notifications::materialize(repo, now)?;
    }
    Ok(ready)
}
