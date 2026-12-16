use super::*;

impl<D: Sql> Partition<'_, D> {
    /// Serialize reservations at the actual provider boundary. A lost response
    /// can be retried with the same attempt without consuming a second slot.
    pub fn slot(&self, attempt: &str, now: i64, rate: u32) -> Result<i64> {
        if !matches!(self.key, Key::DeliveryLimiter(..))
            || !valid(attempt)
            || !(1..=1000).contains(&rate)
        {
            return Err(Error::Forbidden);
        }
        let cutoff = now.saturating_sub(86_400_000).to_string();
        self.db.execute("DELETE FROM quota_attempts WHERE attempt IN (SELECT attempt FROM quota_attempts WHERE starts<? ORDER BY starts LIMIT 100)",&[&cutoff])?;
        if let Some(start) = self.one(
            "SELECT CAST(starts AS TEXT) AS doc FROM quota_attempts WHERE attempt=?",
            &[attempt],
        )? {
            return Ok(start);
        }
        let spacing = 1000u32.div_ceil(rate);
        let start:i64=self.one("INSERT INTO provider_slots(provider,next_ms) VALUES('quota',?1+?2) ON CONFLICT(provider) DO UPDATE SET next_ms=max(next_ms,CAST(?1 AS INTEGER))+?2 RETURNING CAST(next_ms-?2 AS TEXT) AS doc",&[&now.to_string(),&spacing.to_string()])?.ok_or(Error::Storage)?;
        // Keep the wait shorter than the provider attempt lease. Rollback on
        // overload, leaving the dispatcher responsible for a confirmed retry.
        if start > now + 20_000 {
            return Err(Error::Storage);
        }
        self.db.execute(
            "INSERT INTO quota_attempts VALUES(?,?)",
            &[attempt, &start.to_string()],
        )?;
        Ok(start)
    }
}
