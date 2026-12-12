use crate::{Session, calendar::LessonScope, files::Files};
use edaya_authorization::Actor;
use edaya_domain::{
    documents::*,
    files::{Attachment, conflict},
    *,
};
#[path = "documents_annual.rs"]
mod annual;
#[path = "documents_reports.rs"]
mod bulletins;
pub(crate) use bulletins::queue_report;
#[path = "documents_logbook.rs"]
mod diary;
#[path = "documents_finance.rs"]
mod ledger;
pub trait Documents: Files + crate::reports::Reports + crate::finance::Finance {
    fn feedback_status(&self, id: &str, state: &str) -> Result<bool>;
    fn document_labels(&self) -> &'static Catalog;
    fn document_version(&self, data: &serde_json::Value) -> Result<String>;
    fn transcript_results(
        &self,
        student: &StudentId,
        year: &YearId,
    ) -> Result<Vec<results::Report>>;
    fn templates(&self) -> Result<&'static [Template]>;
    fn packet(&self, id: &str) -> Result<Option<Packet>>;
    fn projections(&self) -> Result<Vec<Projection>>;
    fn next_number(&self, kind: &str, year: &YearId) -> Result<u64>;
    fn write_packet(&self, row: &Packet) -> Result<()>;
    fn prior_issuance(&self, p: &Profile, c: Action<'_>) -> Result<Option<String>>;
    fn journal(&self, p: &Profile, c: Action<'_>, id: &str, now: Instant) -> Result<()>;
    fn next_job(&self, now: Instant) -> Result<Option<Packet>>;
    fn bind_document(&self, file: &Attachment) -> Result<()>;
}
#[derive(Clone, Copy)]
pub enum Action<'a> {
    Request(&'a Issue),
    Correct(&'a Issue),
    Retry(&'a Manage),
    Void(&'a Manage),
}
fn missing() -> Error {
    conflict("DOCUMENT_SOURCE_MISSING", "Document source was not found")
}
fn unpublished() -> Error {
    conflict(
        "DOCUMENT_SOURCE_UNPUBLISHED",
        "Official documents require a published source",
    )
}
fn template(repo: &impl Documents, key: &str) -> Result<&'static Template> {
    repo.templates()?
        .iter()
        .find(|v| v.template_key == key)
        .ok_or(Error::Invalid("Invalid document template"))
}
pub fn catalog(repo: &impl Documents, s: &Session) -> Result<Vec<&'static Template>> {
    Ok(repo
        .templates()?
        .iter()
        .filter(|v| v.visible(s.actor.profile().kind))
        .collect())
}
fn permitted(repo: &impl Documents, actor: &Actor, v: &Projection, issue: bool) -> Result<bool> {
    let class = v
        .class_group_id
        .as_ref()
        .map(|id| repo.class(id))
        .transpose()?;
    let kind = actor.profile().kind;
    if !template(repo, &v.template_key)?.visible(kind) || !actor.document(v, class.as_ref(), issue)
    {
        return Ok(false);
    }
    if v.template_key == "annual-report-card.v1"
        && let Some(packet) = repo.packet(&v.id)?
    {
        return annual::permitted(repo, actor, v, &packet.facts, issue);
    }
    if v.template_key == "logbook.v1"
        && let Some(packet) = repo.packet(&v.id)?
    {
        let book = packet.facts.logbook.ok_or(Error::Storage)?;
        match diary::authorize(repo, actor, class.as_ref(), &book) {
            Ok(()) => {}
            Err(Error::Forbidden) => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}
pub fn list(repo: &impl Documents, s: &Session, q: Query) -> Result<Vec<Projection>> {
    let mut out = vec![];
    for v in repo.projections()?.into_iter().filter(|r| q.includes(r)) {
        if permitted(repo, &s.actor, &v, false)? {
            out.push(v)
        }
    }
    Ok(out)
}
pub fn get(repo: &impl Documents, s: &Session, id: &str) -> Result<Projection> {
    let row = repo.packet(id)?.ok_or(Error::Forbidden)?.projection;
    if !permitted(repo, &s.actor, &row, false)? {
        return Err(Error::Forbidden);
    }
    Ok(row)
}
pub fn papers(
    repo: &impl Documents,
    s: &Session,
    q: &documents::Selection,
    after: &str,
) -> Result<Vec<Projection>> {
    s.actor.require_child(&q.student_id)?;
    if s.actor.year().is_some_and(|y| y != &q.academic_year_id) {
        return Err(Error::Forbidden);
    }
    let mut rows: Vec<_> = repo
        .projections()?
        .into_iter()
        .filter(|r| {
            r.id.as_str() > after
                && r.paper()
                && r.student_id.as_ref() == Some(&q.student_id)
                && r.academic_year_id == q.academic_year_id
        })
        .collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    rows.truncate(31);
    Ok(rows)
}
pub fn download(repo: &impl Documents, s: &Session, id: &str) -> Result<Attachment> {
    let row = get(repo, s, id)?;
    if row.status != "ready"
        || !permitted(
            repo,
            &s.actor,
            &row,
            s.actor.profile().kind != Kind::Guardian,
        )?
    {
        return Err(Error::Forbidden);
    }
    let file_id = row
        .artifact_attachment_id
        .as_ref()
        .ok_or(Error::Forbidden)?;
    repo.attachment(file_id)?
        .filter(|a| a.purpose == "document.issuance" && a.owner_id == row.id)
        .ok_or(Error::Forbidden)
}
pub fn file(repo: &impl Documents, s: &Session, id: &str) -> Result<Attachment> {
    if let Some(a) = repo.attachment(id)?
        && a.purpose == "document.issuance"
    {
        let approved = download(repo, s, &a.owner_id)?;
        if approved.id != id {
            return Err(Error::Forbidden);
        }
        return Ok(approved);
    }
    crate::files::read(repo, s, id)
}

pub struct Source {
    pub version: String,
    pub student: Option<Student>,
    pub class: Option<Class>,
    pub year: AcademicYear,
    pub facts: Facts,
}
fn student_name(v: &Student) -> String {
    format!("{} {}", v.first_name, v.last_name)
}
fn school_year(repo: &impl Documents, id: &YearId) -> Result<AcademicYear> {
    repo.school_years()?
        .into_iter()
        .find(|y| y.id == *id)
        .ok_or_else(missing)
}
fn student_source(repo: &impl Documents, school: &School, q: &Issue) -> Result<Source> {
    let key = q.template_key.as_str();
    let (student, enrollment) = if matches!(key, "student-id-card.v1" | "convocation.v1") {
        let id = StudentId::new(&q.source_id)?;
        let row = repo.registered_student(&id)?.ok_or_else(missing)?;
        let enrollment = repo.history(&id)?.into_iter().find(Enrollment::active);
        (row, enrollment)
    } else {
        let row = repo
            .enrollment(&EnrollmentId::new(&q.source_id)?)?
            .ok_or_else(missing)?;
        (repo.student(&row.student_id)?, Some(row))
    };
    let year = school_year(
        repo,
        enrollment
            .as_ref()
            .map(|e| &e.academic_year_id)
            .or(q.academic_year_id.as_ref())
            .ok_or_else(missing)?,
    )?;
    let class = enrollment
        .as_ref()
        .map(|e| repo.class(&e.class_group_id))
        .transpose()?;
    let mut facts = Facts::from_school(school, &year, true);
    let name = student_name(&student);
    facts.student_name = Some(name.clone());
    facts.class_label = class.as_ref().map(|c| c.name.clone());
    facts.matricule = student.identifier.clone();
    let identifier = student.identifier.as_deref().unwrap_or("undefined");
    let version = match key {
        "convocation.v1" => {
            let f = q.staff_fields.as_ref().ok_or_else(missing)?;
            let fields = [&f.recipient, &f.date, &f.location, &f.reason]
                .into_iter()
                .map(|v| v.as_deref().filter(|v| !v.is_empty()).ok_or_else(missing))
                .collect::<Result<Vec<_>>>()?;
            facts.staff_fields = Some(f.clone());
            fields.join("|")
        }
        "student-id-card.v1" => {
            let e = enrollment.ok_or_else(missing)?;
            let portrait = student.photo_attachment_id.as_ref().ok_or_else(|| {
                conflict(
                    "DOCUMENT_ASSET_MISSING",
                    "An approved portrait is required for a student ID card",
                )
            })?;
            facts.birth_date = student.birth_date;
            format!("{portrait}:{}:{identifier}", e.id)
        }
        _ => {
            let e = enrollment.ok_or_else(missing)?;
            if year.status != "published" || key == "schooling-certificate.v1" && !e.active() {
                return Err(unpublished());
            }
            if key == "withdrawal-certificate.v1" && e.end_reason() != Some("withdrawn") {
                return Err(missing());
            }
            let status = if e.active() { "active" } else { "closed" };
            facts.status = Some(status.into());
            facts.end_reason = e.end_reason().map(str::to_owned);
            facts.ended_at = e.ended_at();
            format!(
                "{status}:{}:{}:{}:{name}:{identifier}",
                e.end_reason().unwrap_or(""),
                e.ended_at().map(iso).unwrap_or_default(),
                iso(e.enrolled_at)
            )
        }
    };
    Ok(Source {
        version,
        student: Some(student),
        class,
        year,
        facts,
    })
}
fn operational(
    repo: &impl Documents,
    school: &School,
    q: &mut Issue,
    now: Instant,
) -> Result<Source> {
    let key = q.template_key.as_str();
    let attendance = key == "attendance-sheet.v1";
    let teacher = key == "teacher-timetable.v1";
    let (id, day) = if attendance {
        q.source_id
            .split_once(':')
            .map_or((q.source_id.as_str(), None), |(v, d)| {
                (v, Some(d.to_owned()))
            })
    } else {
        (q.source_id.as_str(), None)
    };
    let (year, class) = if teacher {
        (
            school_year(repo, q.academic_year_id.as_ref().ok_or_else(missing)?)?,
            None,
        )
    } else {
        let c = repo
            .classes()?
            .into_iter()
            .find(|v| v.id.as_str() == id)
            .ok_or_else(missing)?;
        if !attendance
            && q.academic_year_id
                .as_ref()
                .is_some_and(|id| id != &c.academic_year_id)
        {
            return Err(missing());
        }
        (school_year(repo, &c.academic_year_id)?, Some(c))
    };
    let mut facts = Facts::from_school(school, &year, false);
    facts.class_label = class.as_ref().map(|v| v.name.clone());
    let version = if key == "class-roster.v1" || attendance {
        let c = class.as_ref().ok_or_else(missing)?;
        let students = repo.active_students(&c.id)?;
        facts.names = students.iter().map(student_name).collect();
        facts.names.sort_by_key(|v| v.to_lowercase());
        if attendance {
            let day = day.unwrap_or(facts.day(now)?);
            q.source_id = format!("{}:{day}", c.id);
            facts.date = Some(day);
            format!("{}:{}", q.source_id, facts.names.join(","))
        } else {
            let mut ids = students.iter().map(|v| v.id.as_str()).collect::<Vec<_>>();
            ids.sort_unstable();
            ids.join(",")
        }
    } else {
        let classes = repo
            .classes()?
            .into_iter()
            .filter(|c| {
                c.academic_year_id == year.id && class.as_ref().is_none_or(|v| v.id == c.id)
            })
            .collect::<Vec<_>>();
        let scope = LessonScope {
            classes: classes.iter().map(|c| c.id.clone()).collect(),
            lessons: vec![],
            subjects: vec![],
        };
        if teacher {
            let id = ActorId::new(&q.source_id)?;
            let t = repo.teachers(Some(&id))?.pop().ok_or_else(missing)?;
            facts.teacher_name = Some(format!("{} {}", t.first_name, t.last_name))
        }
        let mut versions = vec![];
        for row in repo.sessions(&scope, None)? {
            if !row.timetable_generated
                || row.status == calendar::Status::Cancelled
                || teacher
                    && !row
                        .timetable_teacher_ids
                        .iter()
                        .any(|v| v.as_str() == q.source_id)
            {
                continue;
            }
            let prefix = if teacher {
                format!("{}:", row.class_group_id)
            } else {
                String::new()
            };
            versions.push(format!(
                "{}:{}:{}:{prefix}{}",
                row.id,
                iso(row.starts_at),
                iso(row.ends_at),
                row.display_label
            ));
            facts.sessions.push(SessionLine {
                starts_at: row.starts_at,
                class_label: classes
                    .iter()
                    .find(|c| c.id == row.class_group_id)
                    .map(|c| c.name.clone())
                    .ok_or(Error::Storage)?,
                display_label: row.display_label,
            })
        }
        if versions.is_empty() {
            return Err(conflict(
                "DOCUMENT_TIMETABLE_EMPTY",
                "No timetable sessions exist",
            ));
        }
        versions.join("|")
    };
    Ok(Source {
        version,
        student: None,
        class,
        year,
        facts,
    })
}
fn source(repo: &impl Documents, school: &School, q: &mut Issue, now: Instant) -> Result<Source> {
    match q.template_key.as_str() {
        "logbook.v1" => diary::source(repo, school, q, now),
        "annual-transcript.v1" => bulletins::transcript(repo, school, q),
        "incident-report.v1" => incident_source(repo, school, q),
        "invoice.v1"
        | "receipt.v1"
        | "settlement-quittance.v1"
        | "account-statement.v1"
        | "payment-reminder.v1" => ledger::financial_source(repo, school, q, now),
        "annual-report-card.v1" | "report-card.v1" => {
            bulletins::report_source(repo, school, q, now)
        }
        "student-id-card.v1"
        | "convocation.v1"
        | "withdrawal-certificate.v1"
        | "schooling-certificate.v1"
        | "enrollment-record.v1" => student_source(repo, school, q),
        "class-roster.v1"
        | "class-timetable.v1"
        | "teacher-timetable.v1"
        | "attendance-sheet.v1" => operational(repo, school, q, now),
        _ => Err(conflict(
            "DOCUMENT_TEMPLATE_UNSUPPORTED",
            "This document source is unavailable",
        )),
    }
}
fn assets(
    repo: &impl Documents,
    s: &School,
    student: Option<&Student>,
    key: &str,
) -> Result<Assets> {
    let mut map = Assets::new();
    for (field, id, owner, purpose) in [
        (
            "logoUrl",
            &s.logo_attachment_id,
            s.id.as_str(),
            "school.logo",
        ),
        (
            "crestUrl",
            &s.crest_attachment_id,
            s.id.as_str(),
            "school.crest",
        ),
        (
            "stampUrl",
            &s.stamp_attachment_id,
            s.id.as_str(),
            "school.stamp",
        ),
        (
            "signatureUrl",
            &s.signature_attachment_id,
            s.id.as_str(),
            "school.signature",
        ),
        (
            "photoUrl",
            &student.and_then(|v| v.photo_attachment_id.clone()),
            student.map_or("", |v| v.id.as_str()),
            "student.portrait",
        ),
    ] {
        if let Some(id) = id
            && let Some(a) = repo.attachment(id)?
            && a.school_id == s.id
            && a.owner_id == owner
            && a.purpose == purpose
            && a.status == "ready"
        {
            map.insert(field.into(), a);
        }
    }
    if key == "student-id-card.v1" && !map.contains_key("photoUrl") {
        return Err(conflict("DOCUMENT_ASSET_MISSING", "A portrait is required"));
    }
    Ok(map)
}
fn can_void(actor: &Actor, doc: &Projection) -> Result<()> {
    if actor.profile().kind != Kind::Staff
        || !actor.school_for_year("DOCUMENT_VOID", &doc.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}
fn changed() -> Error {
    conflict(
        "DOCUMENT_INPUT_CONFLICT",
        "Document information has changed",
    )
}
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
fn prepare(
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
    repo: &impl Documents,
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
    Ok(packet.projection.status == "ready")
}
fn incident_source(repo: &impl Documents, school: &School, q: &Issue) -> Result<Source> {
    use incidents::Role;
    let row = repo
        .incident(&q.source_id)?
        .filter(|r| r.school_id == school.id)
        .ok_or_else(missing)?;
    let class = row
        .class_group_id
        .as_ref()
        .map(|id| repo.class(id))
        .transpose()?;
    let year = school_year(
        repo,
        class
            .as_ref()
            .map(|c| &c.academic_year_id)
            .or(q.academic_year_id.as_ref())
            .ok_or_else(missing)?,
    )?;
    let mut facts = Facts::from_school(school, &year, false);
    for p in repo.participants_of(std::slice::from_ref(&row.id))? {
        let role = match p.role {
            Role::Subject => "subject",
            Role::Victim => "victim",
            Role::Witness => "witness",
        };
        facts
            .names
            .push(match repo.registered_student(&p.student_id)? {
                Some(v) => format!("{} ({role})", student_name(&v)),
                None => p.student_id.to_string(),
            });
    }
    let mut reporters = vec![];
    if repo.staff(&row.reporter_id)?.is_none()
        && let Some(t) = repo
            .teachers(Some(&row.reporter_id))?
            .into_iter()
            .find(|t| t.school_id == school.id && t.id == row.reporter_id)
    {
        reporters.push(Signer {
            teacher_id: t.id,
            name: format!("{} {}", t.first_name, t.last_name),
            signature_attachment_id: t.signature_attachment_id,
        });
    }
    let mut paragraphs = vec![row.title];
    if !row.description.is_empty() {
        paragraphs.push(row.description);
    }
    facts.incident = Some(IncidentFacts {
        at: row.date,
        paragraphs,
        reporters,
    });
    Ok(Source {
        version: format!("{}:{}:{}", row.id, row.status, iso(row.updated_at)),
        student: None,
        class,
        year,
        facts,
    })
}
