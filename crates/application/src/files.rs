use crate::{Session, teaching::TeachingWrites};
use edaya_authorization::Actor;
use edaya_domain::{files::Decision, files::*, teaching::Teacher, *};

#[derive(Clone, Copy)]
pub enum Change<'a> {
    Clear(&'a Clear),
    Submit(&'a Photo),
    Publish(&'a Photo),
    Review(&'a Decision),
    Withdraw(&'a Decision),
}
pub trait Files: TeachingWrites {
    fn intent(&self, id: &str) -> Result<Option<Intent>>;
    fn start_upload(&self, p: &Profile, upload: &Intent) -> Result<()>;
    fn accept_upload(&self, p: &Profile, file: &Attachment, now: Instant) -> Result<()>;
    fn detached(&self, id: &str) -> Result<bool>;
    fn detach(&self, id: &str, now: Instant) -> Result<()>;
    fn reserve_object(&self, key: &str, after: Instant) -> Result<()>;
    fn retire_object(&self, id: &str, at: Instant) -> Result<()>;
    fn next_disposal(&self) -> Result<Option<(String, Instant)>>;
    fn disposed(&self, key: &str) -> Result<()>;
    fn asset_school(&self, school: &School) -> Result<()>;
    fn attachment(&self, id: &str) -> Result<Option<Attachment>>;
    fn attachments(&self, ids: &[String]) -> Result<Vec<Attachment>>;
    fn submission(&self, id: &str) -> Result<Option<Submission>>;
    fn photos(&self, student: Option<&StudentId>) -> Result<Vec<Submission>>;
    fn save_photo(&self, row: &Submission) -> Result<()>;
    fn previous_change(&self, p: &Profile, cmd: Change<'_>) -> Result<Option<String>>;
    fn finish_change(&self, p: &Profile, cmd: Change<'_>, id: &str, now: Instant) -> Result<()>;
}
fn allow(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::Forbidden) }
}
pub fn student_access(repo: &impl Files, actor: &Actor, id: &StudentId, write: bool) -> Result<()> {
    if actor.profile().kind == Kind::Guardian && !write {
        return actor.require_child(id);
    }
    if write && actor.profile().kind != Kind::Staff {
        return Err(Error::Forbidden);
    }
    let perm = if write {
        "STUDENT_MANAGE"
    } else {
        "STUDENT_READ"
    };
    if actor.school_grant(perm) {
        return Ok(());
    }
    for entry in repo.history(id)?.into_iter().filter(Enrollment::active) {
        let class = repo.class(&entry.class_group_id)?;
        if actor.report_access(perm, &class, id) {
            return Ok(());
        }
    }
    Err(Error::Forbidden)
}
fn authorize(repo: &impl Files, session: &Session, a: &Attachment, read: bool) -> Result<()> {
    let actor = &session.actor;
    let p = actor.profile();
    allow(a.school_id == p.school_id)?;
    match category(&a.purpose)? {
        Category::Signature => allow(session.teaching.as_ref().is_some_and(|ctx| {
            ctx.teacher.id == p.actor_id
                && ctx.teacher.id.as_str() == a.owner_id
                && ctx.teacher.is_active
                && ctx.teacher.subject_id.as_ref() == Some(&p.subject_id)
        })),
        Category::Asset => {
            allow(a.owner_id == p.school_id.as_str())?;
            if actor.can_manage_asset() {
                return Ok(());
            }
            let mut school = repo.school_info()?;
            allow(
                read && matches!(a.purpose.as_str(), "school.logo" | "school.crest")
                    && school.public_branding_purposes.contains(&a.purpose)
                    && school.asset(&a.purpose)?.as_ref() == Some(&a.id),
            )
        }
        Category::Photo if a.owner_kind == "student" => {
            let id = StudentId::new(&a.owner_id)?;
            let student = repo.student(&id)?;
            allow(student.school_id == p.school_id)?;
            if read && student.photo_attachment_id.as_ref() == Some(&a.id) {
                return student_access(repo, actor, &id, false);
            }
            if !read {
                return if p.kind == Kind::Guardian {
                    actor.require_child(&id)
                } else {
                    student_access(repo, actor, &id, true)
                };
            }
            let row = repo
                .photos(Some(&id))?
                .into_iter()
                .find(|v| v.attachment_id == a.id);
            if p.kind == Kind::Guardian {
                actor.require_child(&id)?;
                allow(row.map_or(a.uploaded_by_id == p.actor_id, |v| {
                    v.submitter_guardian_id == p.actor_id
                }))
            } else {
                allow(row.is_none_or(|v| v.status == "pending"))?;
                student_access(repo, actor, &id, true)
            }
        }
        Category::Photo => {
            let owner = ActorId::new(&a.owner_id)?;
            let photo = match a.owner_kind.as_str() {
                "guardian" => repo.guardian(&owner)?.photo_url,
                "staff" => repo.staff(&owner)?.ok_or(Error::Forbidden)?.photo_url,
                "teacher" => {
                    repo.teachers(Some(&owner))?
                        .pop()
                        .ok_or(Error::Forbidden)?
                        .photo_url
                }
                _ => return Err(Error::Forbidden),
            };
            let published = photo
                .as_deref()
                .is_some_and(|s| s == format!("/core/files/{}/content", a.id));
            allow(actor.file_owner(&a.owner_kind, &a.owner_id, read && published))
        }
    }
}
fn admitted(
    repo: &impl Files,
    s: &Session,
    id: &str,
    now: Instant,
) -> Result<(Intent, Option<Attachment>)> {
    let p = s.actor.profile();
    let intent = repo.intent(id)?.ok_or(Error::Forbidden)?;
    allow(
        intent.role == p.kind
            && intent.caller == p.subject_id
            && intent.attachment.uploaded_by_id == p.actor_id,
    )?;
    authorize(repo, s, &intent.attachment, false)?;
    if repo.detached(id)? {
        return Err(conflict(
            "ATTACHMENT_UPLOAD_RESULT_UNAVAILABLE",
            "The completed attachment is no longer available",
        ));
    }
    let ready = repo.attachment(id)?;
    if ready.is_none() && intent.expires_at <= now {
        return Err(conflict(
            "ATTACHMENT_UPLOAD_EXPIRED",
            "Upload intent has expired",
        ));
    }
    Ok((intent, ready))
}
pub fn create(
    repo: &impl Files,
    s: &Session,
    q: Upload,
    kind: Category,
    max: u32,
    now: Instant,
) -> Result<Intent> {
    let p = s.actor.profile();
    if kind == Category::Signature {
        allow(p.kind == Kind::Teacher)?
    }
    let proposed = q.prepare(kind, p, max, now, || repo.generate_id())?;
    let a = &proposed.attachment;
    authorize(repo, s, a, false)?;
    if repo.intent(&a.id)?.is_some() {
        let (old, ready) = admitted(repo, s, &a.id, now)?;
        if !a.same(&old.attachment) {
            return Err(mismatch());
        }
        if ready.is_some() {
            return Err(conflict(
                "ATTACHMENT_ALREADY_COMPLETED",
                "Use a new attachment identity for a new upload",
            ));
        }
        return Ok(old);
    }
    if repo.attachment(&a.id)?.is_some() {
        return Err(conflict(
            "ATTACHMENT_ALREADY_EXISTS",
            "Use a new attachment identity for a new upload",
        ));
    }
    repo.start_upload(p, &proposed)?;
    Ok(proposed)
}
pub fn pending(repo: &impl Files, s: &Session, id: &str, now: Instant) -> Result<Attachment> {
    let (upload, ready) = admitted(repo, s, id, now)?;
    allow(ready.is_none())?;
    Ok(upload.attachment)
}
/// Reserve before writing to storage, so an interrupted copy can be reclaimed.
/// The key is derived from the authorized upload and the validated digest.
pub fn reserve_copy(
    repo: &impl Files,
    s: &Session,
    id: &str,
    hash: &str,
    now: Instant,
) -> Result<()> {
    let (intent, ready) = admitted(repo, s, id, now)?;
    if let Some(previous) = ready {
        if previous.checksum.as_deref() != Some(hash) {
            return Err(mismatch());
        }
        return Ok(());
    }
    let a = intent.attachment.accept(hash)?;
    repo.reserve_object(&a.storage_key, now + chrono::Duration::hours(2))
}
pub fn due(repo: &impl Files, school: &SchoolId) -> Result<Option<(String, Instant)>> {
    let Some((key, at)) = repo.next_disposal()? else {
        return Ok(None);
    };
    let prefix = format!("{}/", component(school.as_str()));
    if !key.starts_with(&prefix) {
        return Err(Error::Forbidden);
    }
    Ok(Some((key, at)))
}
pub enum Finished {
    Copy(Attachment),
    Ready(Attachment),
    Teacher(Teacher),
}
pub fn complete(
    repo: &impl Files,
    s: &Session,
    kind: Category,
    id: &str,
    q: Option<&Completion>,
    verified: Option<&str>,
    now: Instant,
) -> Result<Finished> {
    let (upload, ready) = admitted(repo, s, id, now)?;
    let a = upload.attachment;
    allow(category(&a.purpose)? == kind)?;
    if let Some(q) = q {
        a.matches(kind, q)?
    } else {
        allow(kind == Category::Signature)?
    }
    let current = || {
        s.teaching
            .as_ref()
            .map(|c| c.teacher.clone())
            .ok_or(Error::Forbidden)
    };
    if let Some(old) = ready {
        return if kind == Category::Signature {
            Ok(Finished::Teacher(current()?))
        } else {
            Ok(Finished::Ready(old))
        };
    }
    let Some(hash) = verified else {
        return Ok(Finished::Copy(a));
    };
    let accepted = a.accept(hash)?;
    repo.accept_upload(s.actor.profile(), &accepted, now)?;
    match kind {
        Category::Signature => {
            let mut teacher = current()?;
            if let Some(previous) = teacher.signature_attachment_id.replace(a.id) {
                repo.retire_object(&previous, now)?;
            }
            repo.update_teacher(&teacher)?;
            Ok(Finished::Teacher(teacher))
        }
        Category::Asset => {
            let mut school = repo.school_info()?;
            if let Some(previous) = school.asset(&a.purpose)?.take() {
                repo.detach(&previous, now)?
            }
            school.set_asset(&a.purpose, Some(a.id))?;
            repo.asset_school(&school)?;
            Ok(Finished::Ready(accepted))
        }
        Category::Photo => Ok(Finished::Ready(accepted)),
    }
}
pub fn clear_asset(repo: &impl Files, s: &Session, purpose: &str, now: Instant) -> Result<School> {
    allow(s.actor.can_manage_asset())?;
    let mut school = repo.school_info()?;
    if let Some(previous) = school.asset(purpose)?.take() {
        repo.detach(&previous, now)?
    }
    school.set_asset(purpose, None)?;
    repo.asset_school(&school)?;
    Ok(school)
}
pub fn clear_signature(repo: &impl Files, s: &Session, q: Clear, now: Instant) -> Result<Teacher> {
    let mut teacher = s.teaching.as_ref().ok_or(Error::Forbidden)?.teacher.clone();
    let p = s.actor.profile();
    let cmd = Change::Clear(&q);
    if repo.previous_change(p, cmd)?.is_some() {
        return Ok(teacher);
    }
    if teacher.signature_attachment_id.as_ref() != Some(&q.attachment_id) {
        return Err(conflict(
            "TEACHER_SIGNATURE_CHANGED",
            "Reload the signature before removing it",
        ));
    }
    repo.retire_object(&q.attachment_id, now)?;
    teacher.signature_attachment_id = None;
    repo.update_teacher(&teacher)?;
    repo.finish_change(p, cmd, teacher.id.as_str(), now)?;
    Ok(teacher)
}
pub fn read(repo: &impl Files, s: &Session, id: &str) -> Result<Attachment> {
    let file = repo.attachment(id)?.ok_or(Error::Missing)?;
    authorize(repo, s, &file, true)?;
    Ok(file)
}
pub fn list(repo: &impl Files, s: &Session, ids: &[String]) -> Result<Vec<Attachment>> {
    let mut rows = vec![];
    for v in repo.attachments(ids)? {
        match authorize(repo, s, &v, true) {
            Ok(()) => rows.push(v),
            Err(Error::Forbidden) => (),
            Err(e) => return Err(e),
        }
    }
    Ok(rows)
}
pub fn grants(repo: &impl Files, s: &Session, batch: Batch) -> Result<Vec<Attachment>> {
    if !(1..=25).contains(&batch.photos.len()) {
        return Err(Error::Invalid("Expected one through 25 portraits"));
    }
    let mut out = Vec::new();
    for photo in batch.photos {
        if let Some(student) = repo.registered_student(&photo.student_id)?
            && student.photo_attachment_id.as_ref() == Some(&photo.attachment_id)
            && !out.iter().any(|a: &Attachment| a.id == photo.attachment_id)
        {
            match read(repo, s, &photo.attachment_id) {
                Ok(a)
                    if a.owner_id == photo.student_id.as_str()
                        && a.purpose == "student.portrait" =>
                {
                    out.push(a)
                }
                Ok(_) | Err(Error::Forbidden | Error::Missing) => (),
                Err(e) => return Err(e),
            }
        }
    }
    Ok(out)
}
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
fn pending_photo(repo: &impl Files, id: &StudentId) -> Result<Option<Submission>> {
    Ok(repo
        .photos(Some(id))?
        .into_iter()
        .find(|r| r.status == "pending"))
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
    if let Some(mut old) = pending_photo(repo, &student.id)? {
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
    if let Some(mut pending) = pending_photo(repo, &q.student_id)? {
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
    let rows = repo.photos(Some(&q.student_id))?;
    let guardian = &s.actor.profile().actor_id;
    let state = if let Some(row) = rows.iter().find(|v| v.status == "pending") {
        State::Pending((&row.submitter_guardian_id == guardian).then(|| Box::new(row.clone())))
    } else if let Some(row) = rows
        .into_iter()
        .find(|v| matches!(v.status.as_str(), "approved" | "rejected"))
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
