use super::*;
use edaya_application::communications::Communications;
use edaya_domain::{communications::*, delivery::Message};
const AUDIENCE: &str = include_str!("audience.sql");
pub(super) fn seed(db: &impl Sql, school: &School) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO notification_settings(slot,doc) VALUES(1,?)",
        &[&encode(&Settings::defaults(school))?],
    )
}
impl<D: Sql> Communications for Store<D> {
    fn preferred_locale(&self, subject: &SubjectId) -> Result<Option<Locale>> {
        Ok(self.query("SELECT json_quote(locale) AS doc FROM account_languages WHERE subject=? AND locale IS NOT NULL",&[subject.as_str()])?.pop())
    }
    fn uses_locale(&self, locale: Locale) -> Result<bool> {
        Ok(!self
            .0
            .documents(
                "SELECT '1' AS doc FROM account_languages WHERE locale=? LIMIT 1",
                &[&locale.choose("fr", "en")],
            )?
            .is_empty())
    }
    fn templates(&self) -> Result<Settings> {
        self.query("SELECT doc FROM notification_settings WHERE slot=1", &[])?
            .pop()
            .ok_or_else(|| {
                Error::Conflict(
                    "NOTIFICATION_TEMPLATES_NOT_FOUND",
                    "Missing school templates".into(),
                )
            })
    }
    fn save_templates(&self, v: &Settings) -> Result<()> {
        self.0.execute(
            "UPDATE notification_settings SET doc=? WHERE slot=1",
            &[&encode(v)?],
        )
    }
    fn announcements(&self) -> Result<Vec<Announcement>> {
        self.query("SELECT doc FROM announcements ORDER BY rowid", &[])
    }
    fn announcement(&self, id: &str) -> Result<Option<Announcement>> {
        Ok(self
            .query("SELECT doc FROM announcements WHERE id=?", &[id])?
            .pop())
    }
    fn write_announcement(&self, v: &Announcement) -> Result<()> {
        self.0.execute("INSERT INTO announcements(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn remove_announcement(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM announcements WHERE id=?", &[id])
    }
    fn has_messages(&self, id: &str) -> Result<bool> {
        Ok(!self
            .0
            .documents(
                "SELECT id AS doc FROM message_deliveries WHERE doc->>'$.announcementId'=? LIMIT 1",
                &[id],
            )?
            .is_empty())
    }
    fn targets(&self, id: Option<&str>) -> Result<Vec<Target>> {
        self.query(
            "SELECT doc FROM announcement_targets WHERE ?1='' OR announcement=?1 ORDER BY rowid",
            &[id.unwrap_or_default()],
        )
    }
    fn target(&self, id: &str) -> Result<Option<Target>> {
        Ok(self
            .query("SELECT doc FROM announcement_targets WHERE id=?", &[id])?
            .pop())
    }
    fn save_target(&self, v: &Target) -> Result<()> {
        self.0.execute("INSERT INTO announcement_targets(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc=excluded.doc",&[&encode(v)?])
    }
    fn remove_target(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM announcement_targets WHERE id=?", &[id])
    }
    fn recipients(&self, id: &str, y: Option<&YearId>, at: Instant) -> Result<Vec<Recipient>> {
        self.query(&format!("{AUDIENCE} SELECT DISTINCT json_object('kind',kind,'id',actor,'subjectId',subject) AS doc FROM audience WHERE announcement=?3 ORDER BY kind,actor"),&[y.map_or("",YearId::as_str),&at.to_rfc3339(),id])
    }
    fn personal_targets(
        &self,
        p: &Profile,
        y: Option<&YearId>,
        at: Instant,
    ) -> Result<Vec<Target>> {
        self.query(&format!("{AUDIENCE} SELECT doc FROM audience WHERE kind=json_extract(?3,'$') AND actor=?4 AND subject=?5 ORDER BY id"),&[y.map_or("",YearId::as_str),&at.to_rfc3339(),&encode(&p.kind)?,p.actor_id.as_str(),p.subject_id.as_str()])
    }
    fn enqueue(&self, v: &Message, context: &edaya_domain::dispatch::Context) -> Result<()> {
        self.0.execute(
            "INSERT INTO message_deliveries(doc,trail) VALUES(?,?) ON CONFLICT(id) DO NOTHING",
            &[
                &encode(v)?,
                &encode(&edaya_domain::dispatch::pending(
                    v,
                    context.snapshot.clone(),
                    v.summary.created_at,
                ))?,
            ],
        )?;
        self.0.execute(
            "INSERT INTO notification_outbox(delivery,scope) VALUES(?,?) ON CONFLICT(delivery) DO NOTHING",
            &[&v.summary.id,&encode(&context.scope)?],
        )?;
        self.delivery_changed(&v.summary.id)
    }
}
