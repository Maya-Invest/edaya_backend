use super::*;

pub fn claim(
    repo: &impl Registry,
    id: &str,
    vault: &dyn Vault,
    now: Instant,
) -> Result<Option<Mail>> {
    let Some(mut r) = repo.invite(id)? else {
        return Ok(None);
    };
    if r.status != Status::Pending || r.delivery_status != Delivery::Queued {
        return Ok(None);
    }
    if r.expires_at <= now {
        r.status = Status::Expired;
        repo.update_invite(&r)?;
        return Ok(None);
    }
    let invitee = match recipient(repo, &r) {
        Ok(p) if p.subject().is_none() => p.name(),
        Ok(_) | Err(Error::Conflict("INVITATION_TARGET_NOT_FOUND", _)) => {
            r.delivery_status = Delivery::Skipped;
            repo.update_invite(&r)?;
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    if r.contact_channel == Medium::Phone {
        let catalog = repo.invitation_catalog()?;
        let permitted = catalog.phone_policy.as_ref().map_or(
            catalog.invitation_sms_enabled && r.phone_method == Some(PhoneMethod::Sms),
            |p| {
                r.phone_method
                    .is_some_and(|m| p.invitation.allowed.contains(&m))
            },
        );
        if !permitted {
            r.delivery_status = Delivery::Skipped;
            repo.update_invite(&r)?;
            return Ok(None);
        }
    }
    let token = vault.open(id, &repo.envelope(id)?.ok_or(Error::Storage)?)?;
    r.delivery_status = Delivery::Uncertain;
    repo.update_invite(&r)?;
    Ok(Some(Mail {
        invitation_id: r.id,
        invitee_name: invitee,
        actor_kind: r.kind,
        token,
        school_name: repo.school_info()?.name,
        destination: r.contact_value,
        locale: repo.invitation_language(id)?,
        phone_method: r.phone_method,
        contact_channel: r.contact_channel,
        expires_at: r.expires_at,
    }))
}
pub fn complete(repo: &impl Local, c: Completion) -> Result<()> {
    let Some(mut row) = repo.invite(&c.id)? else {
        return Ok(());
    };
    if row.status == Status::Pending
        && row.delivery_status == Delivery::Uncertain
        && c.result != Delivery::Queued
    {
        row.delivery_status = c.result;
        repo.update_invite(&row)?;
    }
    Ok(())
}
