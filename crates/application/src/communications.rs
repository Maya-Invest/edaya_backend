use crate::{delivery::Deliveries, staff::StaffWrites};
use edaya_authorization::Actor;
use edaya_domain::{catalog::StaffMember, communications::*, delivery::Message, *};

pub trait Communications: Deliveries + StaffWrites {
    fn preferred_locale(&self, subject: &SubjectId) -> Result<Option<Locale>>;
    fn uses_locale(&self, locale: Locale) -> Result<bool>;
    fn templates(&self) -> Result<Settings>;
    fn save_templates(&self, v: &Settings) -> Result<()>;
    fn announcements(&self) -> Result<Vec<Announcement>>;
    fn announcement(&self, id: &str) -> Result<Option<Announcement>>;
    fn write_announcement(&self, v: &Announcement) -> Result<()>;
    fn remove_announcement(&self, id: &str) -> Result<()>;
    fn has_messages(&self, id: &str) -> Result<bool>;
    fn targets(&self, id: Option<&str>) -> Result<Vec<Target>>;
    fn target(&self, id: &str) -> Result<Option<Target>>;
    fn save_target(&self, v: &Target) -> Result<()>;
    fn remove_target(&self, id: &str) -> Result<()>;
    fn recipients(&self, id: &str, y: Option<&YearId>, now: Instant) -> Result<Vec<Recipient>>;
    fn personal_targets(
        &self,
        p: &Profile,
        y: Option<&YearId>,
        now: Instant,
    ) -> Result<Vec<Target>>;
    fn enqueue(&self, v: &Message, context: &dispatch::Context) -> Result<()>;
}
fn allow(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::Forbidden) }
}
fn manage(a: &Actor, key: &str) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    allow(a.school_grant(key))
}
const LIFECYCLE: &str = "SCHOOL_LIFECYCLE_MANAGE";
const DRAFT: &str = "COMMUNICATION_DRAFT_MANAGE";
pub fn settings(repo: &impl Communications, a: &Actor) -> Result<Settings> {
    manage(a, LIFECYCLE)?;
    let doc = repo.templates()?;
    a.require_staff(&doc.school_id)?;
    Ok(doc)
}
pub fn change(
    repo: &impl Communications,
    a: &Actor,
    q: Configure,
    at: Instant,
    methods: &DeliveryMethods,
) -> Result<Settings> {
    let doc = settings(repo, a)?.update(q, at, methods)?;
    repo.save_templates(&doc)?;
    Ok(doc)
}
pub fn preview(repo: &impl Communications, a: &Actor, q: PreviewInput) -> Result<Preview> {
    manage(a, LIFECYCLE)?;
    q.preview(repo.school_info()?)
}
pub fn contact(repo: &impl Communications, a: &Actor, q: Contact) -> Result<StaffMember> {
    let p = a.profile();
    if p.kind != Kind::Staff {
        return Err(Error::Conflict(
            "NOTIFICATION_CONTACT_UNSUPPORTED_ACTOR",
            "Only linked staff accounts can update notification contact details".into(),
        ));
    }
    let row = repo.staff(&p.actor_id)?.ok_or(Error::Forbidden)?;
    a.require_staff(&row.school_id)?;
    allow(row.account_kind == "human" && row.subject_id.as_ref() == Some(&p.subject_id))?;
    let updated = q.apply(row);
    repo.store_member(&updated)?;
    Ok(updated)
}
fn year(repo: &impl Communications, a: &Actor) -> Result<Option<YearId>> {
    if let Some(id) = a.year() {
        return Ok(Some(id.clone()));
    }
    Ok(repo
        .school_years()?
        .into_iter()
        .find(|y| y.school_id == a.profile().school_id && y.status == "published")
        .map(|y| y.id))
}
fn personal(repo: &impl Communications, a: &Actor, at: Instant) -> Result<Option<Vec<Target>>> {
    let p = a.profile();
    if p.kind == Kind::Staff {
        if a.school_grant("COMMUNICATION_READ") {
            return Ok(None);
        }
        allow(repo.staff(&p.actor_id)?.is_some_and(|row| {
            row.account_kind == "human" && row.subject_id.as_ref() == Some(&p.subject_id)
        }))?
    }
    let y = year(repo, a)?;
    Ok(Some(repo.personal_targets(p, y.as_ref(), at)?))
}
pub fn announcements(
    repo: &impl Communications,
    a: &Actor,
    at: Instant,
) -> Result<Vec<Announcement>> {
    let scope = personal(repo, a, at)?;
    let mut rows = repo.announcements()?;
    rows.retain(|v| {
        v.school_id == a.profile().school_id
            && scope.as_ref().is_none_or(|items| {
                v.visible(at) && items.iter().any(|t| t.announcement_id == v.id)
            })
    });
    Ok(rows)
}
pub fn targets(repo: &impl Communications, a: &Actor, at: Instant) -> Result<Vec<Target>> {
    match personal(repo, a, at)? {
        None => repo.targets(None),
        Some(rows) => Ok(rows),
    }
}
fn get(repo: &impl Communications, a: &Actor, id: &str) -> Result<Announcement> {
    let v = repo.announcement(id)?.ok_or(Error::Forbidden)?;
    a.require_staff(&v.school_id)?;
    Ok(v)
}
pub fn draft(
    repo: &impl Communications,
    a: &Actor,
    q: Create,
    at: Instant,
) -> Result<Announcement> {
    manage(a, DRAFT)?;
    a.require_staff(&q.school_id)?;
    let row = q.draft(at)?;
    if let Some(previous) = repo.announcement(&row.id)? {
        if previous.status != Stage::Draft {
            return Err(Error::Forbidden);
        }
        if previous.title == row.title
            && previous.content == row.content
            && previous.created_by == row.created_by
            && previous.priority == row.priority
            && previous.expires_at == row.expires_at
        {
            return Ok(previous);
        }
    }
    repo.write_announcement(&row)?;
    Ok(row)
}
pub fn edit(repo: &impl Communications, a: &Actor, q: Amend) -> Result<Announcement> {
    manage(a, DRAFT)?;
    let row = get(repo, a, &q.announcement_id)?.update(q)?;
    repo.write_announcement(&row)?;
    Ok(row)
}
pub fn remove(repo: &impl Communications, a: &Actor, id: &str) -> Result<()> {
    manage(a, DRAFT)?;
    get(repo, a, id)?;
    if !repo.targets(Some(id))?.is_empty() || repo.has_messages(id)? {
        return Err(Error::Conflict(
            "ANNOUNCEMENT_HAS_DEPENDENCIES",
            format!("Cannot delete announcement {id}: dependent records still exist"),
        ));
    }
    repo.remove_announcement(id)
}
fn check_target(
    repo: &impl Communications,
    a: &Actor,
    t: &Target,
    send: bool,
    y: Option<&YearId>,
) -> Result<()> {
    let school = &a.profile().school_id;
    let id = t.target_id.as_deref().unwrap_or_default();
    match t.target_kind {
        Audience::ClassGroup => {
            let c = repo.class(&ClassId::new(id)?)?;
            allow(&c.school_id == school)?;
            if send {
                return allow(
                    a.year().is_none_or(|year| year == &c.academic_year_id)
                        && a.class_access("COMMUNICATION_SEND", &c),
                );
            }
        }
        Audience::GradeLevel => {
            let g = GradeId::new(id)?;
            allow(
                repo.grades()?
                    .iter()
                    .any(|r| r.id == g && &r.school_id == school),
            )?;
            if send {
                return allow(
                    a.school_grant("COMMUNICATION_SEND")
                        || y.is_some_and(|y| a.grade_access("COMMUNICATION_SEND", &g, y)),
                );
            }
        }
        Audience::Guardian => allow(
            repo.registered_guardian(&ActorId::new(id)?)?
                .is_some_and(|v| &v.school_id == school),
        )?,
        Audience::StaffMember => allow(
            repo.staff(&ActorId::new(id)?)?
                .is_some_and(|v| &v.school_id == school),
        )?,
        Audience::Student => allow(
            repo.registered_student(&StudentId::new(id)?)?
                .is_some_and(|v| &v.school_id == school),
        )?,
        _ => {}
    }
    allow(!send || a.school_grant("COMMUNICATION_SEND_BROADCAST"))
}
pub fn add(repo: &impl Communications, a: &Actor, q: TargetInput, at: Instant) -> Result<Target> {
    manage(a, DRAFT)?;
    let mut v = q.build(at)?;
    get(repo, a, &v.announcement_id)?;
    check_target(repo, a, &v, false, None)?;
    if let Some(old) = repo.target(&v.id)? {
        allow(old.announcement_id == v.announcement_id)?;
        v.created_at = old.created_at;
    }
    repo.save_target(&v)?;
    Ok(v)
}
pub fn remove_target(repo: &impl Communications, a: &Actor, id: &str) -> Result<()> {
    manage(a, DRAFT)?;
    let t = repo.target(id)?.ok_or(Error::Forbidden)?;
    if get(repo, a, &t.announcement_id)?.status != Stage::Draft {
        return Err(Error::Conflict(
            "ANNOUNCEMENT_TARGET_NOT_DRAFT",
            format!(
                "Cannot delete target {id}: announcement {} is not a draft",
                t.announcement_id
            ),
        ));
    }
    repo.remove_target(id)
}
pub fn publish(
    repo: &impl Communications,
    a: &Actor,
    q: Publish,
    at: Instant,
) -> Result<Announcement> {
    let row = get(repo, a, &q.announcement_id)?;
    let audience = repo.targets(Some(&row.id))?;
    if audience.is_empty() {
        return Err(Error::Conflict(
            "PUBLISH_WITHOUT_TARGETS",
            format!(
                "Announcement {} must define at least one target before publishing",
                row.id
            ),
        ));
    }
    let y = year(repo, a)?;
    for t in audience {
        check_target(repo, a, &t, true, y.as_ref())?
    }
    let publication = q.published_at.or(row.published_at).unwrap_or(at);
    let v = row.published(publication)?;
    repo.write_announcement(&v)?;
    if v.visible(at) {
        let locale = repo.templates()?.default_locale;
        let short = v.content.trim();
        let shortened = if short.encode_utf16().count() > 160 {
            let prefix =
                String::from_utf16_lossy(&short.encode_utf16().take(159).collect::<Vec<_>>());
            let cut = prefix
                .rsplit_once(' ')
                .map(|p| p.0)
                .filter(|s| s.encode_utf16().count() > 96)
                .unwrap_or(&prefix);
            format!("{cut}…")
        } else {
            short.into()
        };
        let vars = std::collections::BTreeMap::from([
            ("schoolName", repo.school_info()?.name),
            ("announcementTitle", v.title.clone()),
            ("announcementBody", v.content.clone()),
            ("announcementBodyShort", shortened),
        ]);
        for r in repo.recipients(&v.id, y.as_ref(), at)? {
            let locale = repo.preferred_locale(&r.subject_id)?.unwrap_or(locale);
            let message = v.message(r)?;
            repo.enqueue(
                &message,
                &dispatch::Context::new(
                    dispatch::Scope::Announcement(y.clone()),
                    locale,
                    &message,
                    &vars,
                ),
            )?
        }
    }
    Ok(v)
}
pub fn archive(repo: &impl Communications, a: &Actor, id: &str) -> Result<Announcement> {
    manage(a, DRAFT)?;
    let v = get(repo, a, id)?.archive()?;
    repo.write_announcement(&v)?;
    Ok(v)
}
