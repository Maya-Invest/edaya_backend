use super::{Sql, Store, encode};
use edaya_application::messaging::{Devices, Messaging};
use edaya_domain::{Error, Instant, Profile, Result, messaging::*};
use sha2::{Digest, Sha256};
use uuid::Uuid;

impl<D: Sql> Devices for Store<D> {
    fn install(
        &self,
        p: &Profile,
        device: &Installation,
        token: Option<&str>,
        now: Instant,
    ) -> Result<()> {
        let provider = encode(&device.provider)?;
        let app = encode(&device.app_id)?;
        let mut args = vec![
            p.subject_id.as_str(),
            provider.as_str(),
            app.as_str(),
            device.installation_id.as_str(),
        ];
        if let Some(token) = token {
            let updated = now.to_rfc3339();
            args.extend([p.actor_id.as_str(), token, &updated]);
            self.0.execute("INSERT INTO push_devices(subject,provider,app,installation,profile,token,updated)
              VALUES(?,json_extract(?,'$'),json_extract(?,'$'),?,?,?,?)
              ON CONFLICT(subject,provider,app,installation) DO UPDATE SET profile=excluded.profile,token=excluded.token,updated=excluded.updated",&args)
        } else {
            self.0.execute("DELETE FROM push_devices WHERE subject=? AND provider=json_extract(?,'$') AND app=json_extract(?,'$') AND installation=?",&args)
        }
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
impl<D: Sql> Messaging for Store<D> {
    fn preferences(&self, account: &Account) -> Result<Option<Settings>> {
        Ok(self
            .query(
                "SELECT doc FROM profile_preferences WHERE scope=?",
                &[&encode(account)?],
            )?
            .pop())
    }
    fn save_preferences(&self, account: &Account, settings: &Settings) -> Result<()> {
        self.0.execute("INSERT INTO profile_preferences(scope,doc) VALUES(?,?) ON CONFLICT(scope) DO UPDATE SET doc=excluded.doc",&[&encode(account)?,&encode(settings)?])
    }
    fn reserve(&self, a: &Account, input: Start, now: Instant) -> Result<Option<Challenge>> {
        let at = now.timestamp_millis().to_string();
        let scope = encode(a)?;
        let kind = encode(&input.kind)?;
        let address = input.value;
        self.0.execute(
            "DELETE FROM contact_challenges WHERE created<CAST(? AS INTEGER)-86400000",
            &[&at],
        )?;
        let quota=self.0.documents("SELECT 'ok' AS doc FROM (SELECT count(*) AS n,max(created) AS recent FROM contact_challenges
         WHERE (subject=?1 OR (kind=?2 AND destination=?3)) AND created>CAST(?4 AS INTEGER)-3600000)
         WHERE n<5 AND (recent IS NULL OR recent<CAST(?4 AS INTEGER)-60000)",
         &[a.subject_id.as_str(),&kind,&address,&at])?;
        if quota.is_empty() {
            return Ok(None);
        }
        let challenge = Uuid::new_v4().to_string();
        let code = fresh_code();
        self.0.execute(
            "UPDATE contact_challenges SET consumed=1 WHERE scope=? AND kind=? AND consumed=0",
            &[&scope, &kind],
        )?;
        self.0.execute("INSERT INTO contact_challenges(id,scope,subject,kind,destination,digest,created) VALUES(?,?,?,?,?,?,?)",
        &[&challenge,&scope,a.subject_id.as_str(),&kind,&address,&proof(&challenge,&code),&at])?;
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
        a: &Account,
        input: Confirm,
        now: Instant,
    ) -> Result<Option<(Medium, String)>> {
        let key = input.challenge.to_ascii_lowercase();
        let data:Option<(Medium,String,u8)>=self.query("UPDATE contact_challenges SET attempts=attempts+1,consumed=(digest=?)
           WHERE id=? AND scope=? AND consumed=0 AND attempts<5 AND created>CAST(? AS INTEGER)-300000
           RETURNING json_array(json(kind),destination,consumed) AS doc",&[&proof(&key,&input.code),&key,&encode(a)?,&now.timestamp_millis().to_string()])?.pop();
        match data {
            Some((kind, dest, 1)) => Ok(Some((kind, dest))),
            Some((_, _, 0)) | None => Ok(None),
            _ => Err(Error::Storage),
        }
    }
}
