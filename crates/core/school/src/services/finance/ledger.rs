use super::*;

pub(super) const RECORD: &str = "PAYMENT_RECORD";
pub(super) const CANCEL: &str = "PAYMENT_CANCEL";
pub(super) const ALLOCATE: &str = "PAYMENT_ALLOCATE";
pub(super) const REVERSE: &str = "PAYMENT_REVERSE";
pub(super) const READ: &str = "PAYMENT_READ";
pub(super) const MANAGE: &str = "FINANCIAL_CATALOG_MANAGE";
pub(super) fn currency(repo: &impl Finance) -> Result<String> {
    repo.school_info()?
        .finance_currency
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            fail(
                "SCHOOL_CURRENCY_REQUIRED",
                "Configure the school currency before using finance",
            )
        })
}
pub(crate) fn agreement(expected: &str, actual: &str) -> Result<()> {
    if expected != actual {
        return Err(fail(
            "CURRENCY_MISMATCH",
            "Financial records must use the configured school currency",
        ));
    }
    Ok(())
}
pub(super) fn finish(
    repo: &impl Finance,
    a: &Actor,
    cmd: Command<'_>,
    id: &str,
    at: Instant,
) -> Result<()> {
    repo.commit_finance(a.profile(), cmd, &Outcome::Id(id.into()), id, at)
}
pub(super) fn get(repo: &impl Finance, id: &str) -> Result<Service> {
    repo.service(id)?.ok_or(Error::Forbidden)
}
pub(super) fn subscription(repo: &impl Finance, id: &str) -> Result<Subscription> {
    repo.subscription(id)?.ok_or(Error::Forbidden)
}
pub(super) fn charge(repo: &impl Finance, id: &str) -> Result<Charge> {
    repo.charge(id)?.ok_or(Error::Forbidden)
}
pub(super) fn required_request(q: &str) -> Result<()> {
    if clean(q)?.encode_utf16().count() > 200 {
        return Err(Error::Invalid("Invalid request identifier"));
    }
    Ok(())
}
