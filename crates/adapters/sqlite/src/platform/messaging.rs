//! The Account object uses the existing contact verification and preference schema.
use super::PlatformStore;
use crate::{Sql, common::encode};
use edaya_school::{
    domain::{Error, Instant, Result, notifications::messaging::*},
    ports::notifications::Messaging,
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

impl<D: Sql> PlatformStore<D> {
    pub fn messaging(&self) -> &impl Messaging {
        self
    }
}

fn fresh_code() -> String {
    // Use the first 32 random bits, before the UUID version and variant fields.
    loop {
        let n = Uuid::new_v4().as_fields().0;
        if n < 4_294_000_000 {
            return format!("{:06}", n % 1_000_000);
        }
    }
}

fn proof(id: &str, code: &str) -> String {
    format!("{:x}", Sha256::digest(format!("{id}:{code}")))
}

impl<D: Sql> Messaging for PlatformStore<D> {
    fn preferences(&self, account: &Account) -> Result<Option<Settings>> {
        Ok(self
            .0
            .query(
                "SELECT doc FROM profile_preferences WHERE scope=?",
                &[&encode(account)?],
            )?
            .pop())
    }

    fn save_preferences(&self, account: &Account, settings: &Settings) -> Result<()> {
        self.0.0.execute(
            "INSERT INTO profile_preferences(scope, doc) VALUES(?, ?)
             ON CONFLICT(scope) DO UPDATE SET doc = excluded.doc",
            &[&encode(account)?, &encode(settings)?],
        )
    }

    fn reserve(&self, account: &Account, input: Start, now: Instant) -> Result<Option<Challenge>> {
        let db = &self.0.0;
        let at = now.timestamp_millis().to_string();
        let scope = encode(account)?;
        let subject = account.subject_id.as_str();
        let kind = encode(&input.kind)?;
        let address = input.value;
        db.execute(
            "DELETE FROM contact_challenges WHERE created < CAST(? AS INTEGER) - 86400000",
            &[&at],
        )?;
        let quota = db.documents(
            "SELECT 'ok' AS doc FROM (
                SELECT count(*) AS n, max(created) AS recent FROM contact_challenges
                WHERE (subject = ?1 OR (kind = ?2 AND destination = ?3))
                  AND created > CAST(?4 AS INTEGER) - 3600000
             )
             WHERE n < 5 AND (recent IS NULL OR recent < CAST(?4 AS INTEGER) - 60000)",
            &[subject, &kind, &address, &at],
        )?;
        if quota.is_empty() {
            return Ok(None);
        }
        let challenge = Uuid::new_v4().to_string();
        let code = fresh_code();
        db.execute(
            "UPDATE contact_challenges SET consumed = 1 WHERE scope = ? AND kind = ? AND consumed = 0",
            &[&scope, &kind],
        )?;
        db.execute(
            "INSERT INTO contact_challenges(id, scope, subject, kind, destination, digest, created)
             VALUES(?, ?, ?, ?, ?, ?, ?)",
            &[
                &challenge,
                &scope,
                subject,
                &kind,
                &address,
                &proof(&challenge, &code),
                &at,
            ],
        )?;
        Ok(Some(Challenge {
            challenge,
            kind: input.kind,
            destination: address,
            code,
            locale: input.locale,
        }))
    }

    fn confirm(
        &self,
        account: &Account,
        input: Confirm,
        now: Instant,
    ) -> Result<Option<(Medium, String)>> {
        let key = input.challenge.to_ascii_lowercase();
        let data = self
            .0
            .query::<(Medium, String, u8)>(
                "UPDATE contact_challenges SET attempts = attempts + 1, consumed = (digest = ?)
             WHERE id = ? AND scope = ? AND consumed = 0 AND attempts < 5
               AND created > CAST(? AS INTEGER) - 300000
             RETURNING json_array(json(kind), destination, consumed) AS doc",
                &[
                    &proof(&key, &input.code),
                    &key,
                    &encode(account)?,
                    &now.timestamp_millis().to_string(),
                ],
            )?
            .pop();
        match data {
            Some((kind, dest, 1)) => Ok(Some((kind, dest))),
            Some((_, _, 0)) | None => Ok(None),
            _ => Err(Error::Storage),
        }
    }
}
