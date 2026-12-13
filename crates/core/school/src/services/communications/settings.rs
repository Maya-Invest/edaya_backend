use super::*;

pub(super) fn allow(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(Error::Forbidden) }
}
pub(super) fn manage(a: &Actor, key: &str) -> Result<()> {
    a.require_staff(&a.profile().school_id)?;
    allow(a.school_grant(key))
}
const LIFECYCLE: &str = "SCHOOL_LIFECYCLE_MANAGE";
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
