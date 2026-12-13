//! Publication leases for Cloudflare Queues. The queue carries a random ticket,
//! since a delivery id can itself encode the recipient. Only the owner can resolve it.
use crate::Sql;
use edaya_school::domain::{Instant, Result, SchoolId};

pub(crate) const PAGE: usize = 32;
const LEASE_MS: i64 = 120_000;
const IN_FLIGHT: usize = 128;

pub struct Publication {
    pub tickets: Vec<String>,
    pub wake_ms: Option<i64>,
}

pub(crate) fn begin(db: &impl Sql, now: Instant) -> Result<(String, usize)> {
    let ts = now.timestamp_millis();
    db.execute(
        "DELETE FROM dispatch_leases WHERE expires<=?",
        &[&ts.to_string()],
    )?;
    // Count only live tickets, stopping at the per-object limit. Acknowledged
    // jobs free their slot on claim. Quarantined jobs never block new mail.
    let occupied = db
        .documents(
            "SELECT CAST(count(*) AS TEXT) AS doc FROM
         (SELECT 1 FROM dispatch_leases WHERE expires IS NOT NULL ORDER BY expires LIMIT ?)",
            &[&IN_FLIGHT.to_string()],
        )?
        .pop()
        .and_then(|s| s.parse::<usize>().ok())
        .ok_or(edaya_school::domain::Error::Storage)?;
    Ok((
        (ts + LEASE_MS).to_string(),
        IN_FLIGHT.saturating_sub(occupied),
    ))
}

pub(crate) fn publication(
    db: &impl Sql,
    tickets: Vec<String>,
    future: Option<Instant>,
    now: Instant,
) -> Result<Publication> {
    let expiry = db
        .documents(
            "SELECT CAST(expires AS TEXT) AS doc FROM dispatch_leases WHERE expires IS NOT NULL ORDER BY expires LIMIT 1",
            &[],
        )?
        .pop()
        .map(|s| {
            s.parse::<i64>()
                .map_err(|_| edaya_school::domain::Error::Storage)
        })
        .transpose()?;
    let wake_ms = [
        expiry,
        future.map(|t| t.timestamp_millis()),
        (tickets.len() >= PAGE).then_some(now.timestamp_millis() + 100),
    ]
    .into_iter()
    .flatten()
    .min();
    Ok(Publication { tickets, wake_ms })
}

/// A failed publish can be retried quickly. A late failure cannot remove a replacement.
pub fn release(db: &impl Sql, tickets: &[String]) -> Result<()> {
    db.execute(
        "DELETE FROM dispatch_leases WHERE ticket IN (SELECT value FROM json_each(?))",
        &[&crate::common::encode(&tickets)?],
    )
}

/// A dead-lettered reference remains resolvable for manual replay. The normal
/// alarm must not create an endless series of new retries for the same version.
pub fn quarantine(db: &impl Sql, ticket: &str) -> Result<()> {
    db.execute(
        "UPDATE dispatch_leases SET expires=NULL WHERE ticket=?",
        &[ticket],
    )
}

pub enum Invitation {
    Administration(String),
    Profile(SchoolId, String),
}
