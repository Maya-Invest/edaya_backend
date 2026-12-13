use crate::{Sql, Store, common::encode};
use edaya_school::{
    domain::{Instant, Profile, Result, notifications::messaging::Installation},
    ports::notifications::Devices,
};

impl<D: Sql> Devices for Store<D> {
    fn install(
        &self,
        profile: &Profile,
        device: &Installation,
        token: Option<&str>,
        now: Instant,
    ) -> Result<()> {
        let provider = encode(&device.provider)?;
        let app = encode(&device.app_id)?;
        let subject = profile.subject_id.as_str();
        let installation = device.installation_id.as_str();
        match token {
            Some(token) => self.0.execute(
                "INSERT INTO push_devices(subject, provider, app, installation, profile, token, updated)
                 VALUES (?, json_extract(?, '$'), json_extract(?, '$'), ?, ?, ?, ?)
                 ON CONFLICT(subject, provider, app, installation) DO UPDATE SET
                    profile = excluded.profile, token = excluded.token, updated = excluded.updated",
                &[subject, &provider, &app, installation, profile.actor_id.as_str(), token, &now.to_rfc3339()],
            ),
            None => self.0.execute(
                "DELETE FROM push_devices
                 WHERE subject = ? AND provider = json_extract(?, '$')
                   AND app = json_extract(?, '$') AND installation = ?",
                &[subject, &provider, &app, installation],
            ),
        }
    }
}
