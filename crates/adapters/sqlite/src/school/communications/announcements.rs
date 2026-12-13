//! Templates, publication and the personal announcement catalog.
use crate::{Sql, Store, common::encode};
use edaya_school::{
    domain::{
        Error, Instant, Profile, Result, School, SubjectId, YearId,
        communications::{Announcement, Locale, Recipient, Settings, Target},
        notifications::{delivery::Message, dispatch, messaging::Account},
    },
    ports::communications::Communications,
};

// Personal reads and send-time checks restrict the roster to one active profile.
const PROFILE_AUDIENCE: &str = concat!(
    include_str!("sql/accounts.sql"),
    ", profiles AS MATERIALIZED (
        SELECT * FROM accounts WHERE kind = json_extract(?3, '$') AND actor = ?4 AND subject = ?5
     ) ",
    include_str!("sql/roster.sql"),
    include_str!("sql/audience.sql"),
);

pub(in crate::school) fn seed(db: &impl Sql, school: &School) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO notification_settings(slot,doc) VALUES(1,?)",
        &[&encode(&Settings::defaults(school))?],
    )
}

impl<D: Sql> Communications for Store<D> {
    fn preferred_locale(&self, subject: &SubjectId) -> Result<Option<Locale>> {
        Ok(self.query(
            "SELECT json_quote(locale) AS doc FROM account_languages WHERE subject = ? AND locale IS NOT NULL",
            &[subject.as_str()],
        )?.pop())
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

    fn announcements(&self, ids: Option<&[&str]>) -> Result<Vec<Announcement>> {
        match ids {
            None => self.query("SELECT doc FROM announcements ORDER BY rowid", &[]),
            Some([]) => Ok(Vec::new()),
            Some(ids) => self.query(
                "SELECT doc FROM announcements WHERE id IN (SELECT value FROM json_each(?)) ORDER BY rowid",
                &[&encode(&ids)?],
            ),
        }
    }

    fn announcement(&self, id: &str) -> Result<Option<Announcement>> {
        Ok(self
            .query("SELECT doc FROM announcements WHERE id=?", &[id])?
            .pop())
    }

    fn write_announcement(&self, v: &Announcement) -> Result<()> {
        self.0.execute(
            "INSERT INTO announcements(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc = excluded.doc",
            &[&encode(v)?],
        )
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
        match id {
            Some(id) => self.query(
                "SELECT doc FROM announcement_targets WHERE announcement = ? ORDER BY rowid",
                &[id],
            ),
            None => self.query("SELECT doc FROM announcement_targets ORDER BY rowid", &[]),
        }
    }

    fn target(&self, id: &str) -> Result<Option<Target>> {
        Ok(self
            .query("SELECT doc FROM announcement_targets WHERE id=?", &[id])?
            .pop())
    }

    fn save_target(&self, v: &Target) -> Result<()> {
        self.0.execute(
            "INSERT INTO announcement_targets(doc) VALUES(?) ON CONFLICT(id) DO UPDATE SET doc = excluded.doc",
            &[&encode(v)?],
        )
    }

    fn remove_target(&self, id: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM announcement_targets WHERE id=?", &[id])
    }

    fn recipients_with_locales(
        &self,
        id: &str,
        year: Option<&YearId>,
        at: Instant,
    ) -> Result<Vec<(Recipient, Option<Locale>)>> {
        self.query(
            concat!(
                include_str!("sql/accounts.sql"),
                ", profiles AS MATERIALIZED (SELECT * FROM accounts WHERE subject IS NOT NULL) ",
                include_str!("sql/roster.sql"),
                include_str!("sql/audience.sql"),
                " SELECT DISTINCT json_array(
                    json_object('kind', a.kind, 'id', a.actor, 'subjectId', a.subject), l.locale
                  ) AS doc
                  FROM audience a LEFT JOIN account_languages l ON l.subject = a.subject
                  WHERE a.announcement = ?3 ORDER BY a.kind, a.actor"
            ),
            &[year.map_or("", YearId::as_str), &at.to_rfc3339(), id],
        )
    }

    fn is_recipient(
        &self,
        id: &str,
        year: Option<&YearId>,
        at: Instant,
        account: &Account,
    ) -> Result<bool> {
        let sql = format!(
            "{PROFILE_AUDIENCE}
            SELECT '1' AS doc FROM audience WHERE school = ?6 AND announcement = ?7 LIMIT 1"
        );
        let rows = self.0.documents(
            &sql,
            &[
                year.map_or("", YearId::as_str),
                &at.to_rfc3339(),
                &encode(&account.kind)?,
                account.profile_id.as_str(),
                account.subject_id.as_str(),
                account.school_id.as_str(),
                id,
            ],
        )?;
        Ok(!rows.is_empty())
    }

    fn personal_targets(
        &self,
        profile: &Profile,
        year: Option<&YearId>,
        at: Instant,
    ) -> Result<Vec<Target>> {
        let sql =
            format!("{PROFILE_AUDIENCE} SELECT doc FROM audience WHERE school = ?6 ORDER BY id");
        self.query(
            &sql,
            &[
                year.map_or("", YearId::as_str),
                &at.to_rfc3339(),
                &encode(&profile.kind)?,
                profile.actor_id.as_str(),
                profile.subject_id.as_str(),
                profile.school_id.as_str(),
            ],
        )
    }

    fn enqueue(&self, v: &Message, context: &dispatch::Context) -> Result<()> {
        self.0.execute(
            "INSERT INTO message_deliveries(doc,trail) VALUES(?,?) ON CONFLICT(id) DO NOTHING",
            &[
                &encode(v)?,
                &encode(&dispatch::pending(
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
