use super::*;

fn ready_portrait(
    repo: &impl Files,
    id: &StudentId,
    attachment: &str,
    max: u32,
) -> Result<Attachment> {
    repo.attachment(attachment)?
        .filter(|a| {
            a.owner_kind == "student"
                && a.owner_id == id.as_str()
                && a.purpose == "student.portrait"
                && a.mime_type == "image/jpeg"
                && a.size_bytes <= max
                && a.status == "ready"
        })
        .ok_or_else(|| {
            conflict(
                "STUDENT_PHOTO_ATTACHMENT_INVALID",
                "A completed student portrait upload is required",
            )
        })
}
fn find(repo: &impl Files, id: &str) -> Result<Submission> {
    repo.submission(id)?.ok_or_else(|| {
        conflict(
            "STUDENT_PHOTO_RESULT_UNAVAILABLE",
            "The photo submission is no longer available",
        )
    })
}
pub fn submit(
    repo: &impl Files,
    s: &Session,
    q: Photo,
    max: u32,
    now: Instant,
) -> Result<Submission> {
    let p = s.actor.profile();
    s.actor.require_child(&q.student_id)?;
    let a = ready_portrait(repo, &q.student_id, &q.attachment_id, max)?;
    let cmd = Change::Submit(&q);
    if let Some(id) = repo.previous_change(p, cmd)? {
        return find(repo, &id);
    }
    authorize(repo, s, &a, true)?;
    let student = repo.student(&q.student_id)?;
    if student.photo_attachment_id.as_ref() == Some(&a.id) {
        return Err(conflict(
            "STUDENT_PHOTO_ALREADY_PUBLISHED",
            "This portrait is already published",
        ));
    }
    let mut version = 1;
    if let Some(mut old) = repo.pending_photo(&student.id)? {
        if old.attachment_id == a.id && old.submitter_guardian_id == p.actor_id {
            repo.finish_change(p, cmd, &old.id, now)?;
            return Ok(old);
        }
        version = old.version + 1;
        old.change("superseded", None, now);
        if old.attachment_id != a.id {
            repo.detach(&old.attachment_id, now)?
        }
        repo.save_photo(&old)?
    }
    let row = Submission {
        id: format!("sps-{}", repo.generate_id()),
        student_id: student.id,
        school_id: p.school_id.clone(),
        attachment_id: a.id,
        version,
        submitter_guardian_id: p.actor_id.clone(),
        status: "pending".into(),
        reviewer_staff_id: None,
        reviewed_at: None,
        rejection_reason: None,
        created_at: now,
        updated_at: now,
    };
    if matches!(row.status.as_str(), "withdrawn" | "rejected") {
        repo.detach(&row.attachment_id, now)?
    }
    repo.save_photo(&row)?;
    repo.finish_change(p, cmd, &row.id, now)?;
    Ok(row)
}
fn publish_image(
    repo: &impl Files,
    id: &StudentId,
    a: Attachment,
    now: Instant,
) -> Result<Student> {
    let mut student = repo.student(id)?;
    if let Some(previous) = student.photo_attachment_id.as_ref()
        && previous != &a.id
    {
        repo.detach(previous, now)?
    }
    student.photo_url = Some(format!("/core/files/{}/content", a.id));
    student.photo_attachment_id = Some(a.id);
    repo.update_student(&student)?;
    Ok(student)
}
pub fn decide(
    repo: &impl Files,
    s: &Session,
    q: Decision,
    review: bool,
    max: u32,
    now: Instant,
) -> Result<Submission> {
    let p = s.actor.profile();
    let mut row = repo.submission(&q.submission_id)?.ok_or(Error::Forbidden)?;
    let cmd = if review {
        student_access(repo, &s.actor, &row.student_id, true)?;
        match q.decision.as_deref() {
            Some("reject")
                if q.rejection_reason
                    .as_ref()
                    .is_none_or(|v| v.trim().is_empty()) =>
            {
                return Err(conflict(
                    "STUDENT_PHOTO_REJECTION_REASON_REQUIRED",
                    "A rejection reason is required",
                ));
            }
            Some("approve" | "reject") => (),
            _ => return Err(Error::Invalid("Invalid decision")),
        }
        Change::Review(&q)
    } else {
        allow(row.submitter_guardian_id == p.actor_id)?;
        s.actor.require_child(&row.student_id)?;
        Change::Withdraw(&q)
    };
    if repo.previous_change(p, cmd)?.is_some() {
        return Ok(row);
    }
    if row.status != "pending" {
        return Err(conflict(
            "STUDENT_PHOTO_NOT_PENDING",
            "Only pending submissions may be changed",
        ));
    }
    if row.version != q.expected_version {
        return Err(conflict(
            "STUDENT_PHOTO_VERSION_CONFLICT",
            "The submission was changed",
        ));
    }
    if !review {
        row.change("withdrawn", None, now)
    } else if q.decision.as_deref() == Some("approve") {
        let a = ready_portrait(repo, &row.student_id, &row.attachment_id, max)?;
        publish_image(repo, &row.student_id, a, now)?;
        row.change("approved", Some(p.actor_id.clone()), now)
    } else {
        row.rejection_reason = q.rejection_reason.as_ref().map(|v| v.trim().to_owned());
        row.change("rejected", Some(p.actor_id.clone()), now)
    }
    if matches!(row.status.as_str(), "withdrawn" | "rejected") {
        repo.detach(&row.attachment_id, now)?
    }
    repo.save_photo(&row)?;
    repo.finish_change(p, cmd, &row.id, now)?;
    Ok(row)
}
pub fn publish(
    repo: &impl Files,
    s: &Session,
    q: Photo,
    max: u32,
    now: Instant,
) -> Result<Student> {
    let p = s.actor.profile();
    let cmd = Change::Publish(&q);
    student_access(repo, &s.actor, &q.student_id, true)?;
    let a = ready_portrait(repo, &q.student_id, &q.attachment_id, max)?;
    if repo.previous_change(p, cmd)?.is_some() {
        return repo.student(&q.student_id);
    }
    if let Some(mut pending) = repo.pending_photo(&q.student_id)? {
        pending.change("superseded", Some(p.actor_id.clone()), now);
        if pending.attachment_id != a.id {
            repo.detach(&pending.attachment_id, now)?
        }
        repo.save_photo(&pending)?
    }
    let student = publish_image(repo, &q.student_id, a, now)?;
    repo.finish_change(p, cmd, student.id.as_str(), now)?;
    Ok(student)
}
pub fn visible(repo: &impl Files, s: &Session, id: Option<&StudentId>) -> Result<Vec<Submission>> {
    let mut rows = vec![];
    for row in repo.photos(id)? {
        match student_access(repo, &s.actor, &row.student_id, false) {
            Ok(()) if s.actor.profile().kind != Kind::Teacher => rows.push(row),
            Ok(()) | Err(Error::Forbidden) => (),
            Err(e) => return Err(e),
        }
    }
    Ok(rows)
}
pub enum State {
    None,
    Pending(Option<Box<Submission>>),
    Rejected(Option<String>),
}
pub fn child(repo: &impl Files, s: &Session, q: &Child) -> Result<(Student, State)> {
    s.actor.require_child(&q.student_id)?;
    allow(
        s.actor.year().is_none_or(|y| y == &q.academic_year_id)
            && repo.has_year(&q.academic_year_id)?,
    )?;
    let student = repo.student(&q.student_id)?;
    let guardian = &s.actor.profile().actor_id;
    let state = if let Some(row) = repo.pending_photo(&q.student_id)? {
        State::Pending((&row.submitter_guardian_id == guardian).then(|| Box::new(row)))
    } else if let Some(row) = repo.latest_review(&q.student_id)?
        && row.status == "rejected"
        && &row.submitter_guardian_id == guardian
    {
        State::Rejected(row.rejection_reason)
    } else {
        State::None
    };
    Ok((student, state))
}
pub fn validate_photo(
    repo: &impl Files,
    kind: &str,
    owner: &ActorId,
    previous: Option<String>,
    url: &Option<String>,
) -> Result<()> {
    if let Some(path) = url
        && &previous != url
    {
        let invalid = || {
            conflict(
                "PROFILE_PHOTO_URL_INVALID",
                "Portrait URL must reference this owner’s completed portrait",
            )
        };
        let id = path
            .strip_prefix("/core/files/")
            .and_then(|s| s.strip_suffix("/content"))
            .filter(|s| !s.contains(['/', '?', '#']))
            .ok_or_else(invalid)?;
        repo.attachment(id)?
            .filter(|a| {
                a.owner_kind == kind
                    && a.owner_id == owner.as_str()
                    && a.purpose == format!("{kind}.portrait")
                    && a.mime_type == "image/jpeg"
                    && a.status == "ready"
            })
            .ok_or_else(invalid)?;
    }
    Ok(())
}
