use super::*;

pub(super) fn missing() -> Error {
    conflict("DOCUMENT_SOURCE_MISSING", "Document source was not found")
}
pub(super) fn unpublished() -> Error {
    conflict(
        "DOCUMENT_SOURCE_UNPUBLISHED",
        "Official documents require a published source",
    )
}
pub(super) fn template(repo: &impl Documents, key: &str) -> Result<&'static Template> {
    repo.templates()?
        .iter()
        .find(|v| v.template_key == key)
        .ok_or(Error::Invalid("Invalid document template"))
}
pub(super) fn permitted(
    repo: &impl Documents,
    actor: &Actor,
    v: &Projection,
    issue: bool,
) -> Result<bool> {
    let class = v
        .class_group_id
        .as_ref()
        .map(|id| repo.class(id))
        .transpose()?;
    permitted_in(repo, actor, v, class.as_ref(), issue)
}

pub(super) fn permitted_in(
    repo: &impl Documents,
    actor: &Actor,
    v: &Projection,
    class: Option<&Class>,
    issue: bool,
) -> Result<bool> {
    let kind = actor.profile().kind;
    if !template(repo, &v.template_key)?.visible(kind) || !actor.document(v, class, issue) {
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
        match diary::authorize(repo, actor, class, &book) {
            Ok(()) => {}
            Err(Error::Forbidden) => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}
pub(super) fn can_void(actor: &Actor, doc: &Projection) -> Result<()> {
    if actor.profile().kind != Kind::Staff
        || !actor.school_for_year("DOCUMENT_VOID", &doc.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    Ok(())
}
pub(super) fn changed() -> Error {
    conflict(
        "DOCUMENT_INPUT_CONFLICT",
        "Document information has changed",
    )
}
