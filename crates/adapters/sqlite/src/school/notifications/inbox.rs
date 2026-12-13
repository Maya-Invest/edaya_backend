use crate::{Sql, Store, common::encode};
use chrono::SecondsFormat;
use edaya_school::{
    domain::{Error, Instant, Profile, Result, SchoolId, notifications::delivery::Message},
    ports::notifications::{Deliveries, InboxPage},
};

// A separate continuation query lets SQLite seek directly to the cursor in
// deliveries_by_recipient. Both forms share the projection and recipient scope.
const FIRST_PAGE: &str = concat!(
    include_str!("sql/inbox.sql"),
    " ORDER BY sent DESC, id DESC LIMIT CAST(?5 AS INTEGER)"
);
const NEXT_PAGE: &str = concat!(
    include_str!("sql/inbox.sql"),
    " AND (sent, id) < (?6, ?7) ORDER BY sent DESC, id DESC LIMIT CAST(?5 AS INTEGER)"
);

impl<D: Sql> Deliveries for Store<D> {
    fn messages(&self, school: &SchoolId, personal: Option<&Profile>) -> Result<Vec<Message>> {
        if let Some(p) = personal {
            self.query(
                "SELECT doc FROM message_deliveries
                 WHERE school = ? AND subject = ? AND kind = json_extract(?, '$') AND recipient = ?
                 ORDER BY rowid",
                &[
                    school.as_str(),
                    p.subject_id.as_str(),
                    &encode(&p.kind)?,
                    p.actor_id.as_str(),
                ],
            )
        } else {
            self.query(
                "SELECT doc FROM message_deliveries WHERE school = ? ORDER BY rowid",
                &[school.as_str()],
            )
        }
    }

    fn inbox(
        &self,
        p: &Profile,
        limit: u32,
        cursor: Option<(Instant, String)>,
    ) -> Result<InboxPage> {
        let kind = encode(&p.kind)?;
        let mut args = vec![
            p.school_id.as_str(),
            p.subject_id.as_str(),
            kind.as_str(),
            p.actor_id.as_str(),
        ];
        let unread_count = self
            .query(
                "SELECT CAST(count(*) AS TEXT) AS doc FROM message_deliveries
             WHERE school = ? AND subject = ? AND kind = json_extract(?, '$') AND recipient = ?
               AND coalesce(doc->>'$.eventKey','') <> 'conversation.message'
               AND doc->>'$.status' <> 'read'",
                &args,
            )?
            .pop()
            .ok_or(Error::Storage)?;

        let size = (limit + 1).to_string();
        args.push(&size);
        let mut items = if let Some((at, id)) = cursor {
            let sent = at.to_rfc3339_opts(SecondsFormat::Millis, true);
            args.extend([sent.as_str(), id.as_str()]);
            self.query(NEXT_PAGE, &args)?
        } else {
            self.query(FIRST_PAGE, &args)?
        };
        let more = items.len() > limit as usize;
        items.truncate(limit as usize);
        Ok(InboxPage {
            items,
            unread_count,
            more,
        })
    }

    fn update_delivery(&self, message: &Message) -> Result<()> {
        self.0.execute(
            "UPDATE message_deliveries SET doc = ? WHERE id = ? AND school = ?",
            &[
                &encode(message)?,
                &message.summary.id,
                message.summary.school_id.as_str(),
            ],
        )?;
        self.delivery_changed(&message.summary.id)
    }
}
