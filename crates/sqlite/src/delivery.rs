use super::{Sql, Store, encode};
use chrono::SecondsFormat;
use edaya_application::delivery::{Deliveries, InboxPage, InspectionStore};
use edaya_domain::{delivery::*, *};

pub(super) fn seed(db: &impl Sql, row: &Delivery) -> Result<()> {
    let trail = row
        .trail
        .as_ref()
        .map(encode)
        .transpose()?
        .unwrap_or_default();
    db.execute(
        "INSERT INTO message_deliveries(doc,trail) VALUES(?,nullif(?,''))",
        &[&encode(&row.message)?, &trail],
    )
}

impl<D: Sql> InspectionStore for Store<D> {
    fn delivery(&self, id: &str) -> Result<Option<Delivery>> {
        Ok(self.query("SELECT json_object('message',json(doc),'trail',json(trail)) AS doc FROM message_deliveries WHERE id=?",&[id])?.pop())
    }

    fn scan(&self, q: &Filter, offset: u32, limit: u32) -> Result<Vec<Delivery>> {
        self.query("SELECT json_object('message',json(doc),'trail',json(trail)) AS doc FROM message_deliveries
            WHERE (?1->>'$.schoolId' IS NULL OR school=?1->>'$.schoolId')
            AND (?1->>'$.announcementId' IS NULL OR doc->>'$.announcementId'=?1->>'$.announcementId')
            AND (?1->>'$.eventKey' IS NULL OR doc->>'$.eventKey'=?1->>'$.eventKey')
            AND (?1->>'$.sourceKey' IS NULL OR doc->>'$.sourceKey'=?1->>'$.sourceKey')
            AND (?1->>'$.recipientKind' IS NULL OR kind=?1->>'$.recipientKind')
            AND (?1->>'$.recipientId' IS NULL OR recipient=?1->>'$.recipientId')
            AND (?1->>'$.from' IS NULL OR julianday(created)>=julianday(?1->>'$.from'))
            AND (?1->>'$.to' IS NULL OR julianday(created)<=julianday(?1->>'$.to'))
            ORDER BY created DESC,id DESC LIMIT CAST(?2 AS INTEGER) OFFSET CAST(?3 AS INTEGER)",
            &[&encode(q)?,&limit.to_string(),&offset.to_string()])
    }
}

impl<D: Sql> Deliveries for Store<D> {
    fn messages(&self, school: &SchoolId, personal: Option<&Profile>) -> Result<Vec<Message>> {
        if let Some(p) = personal {
            self.query("SELECT doc FROM message_deliveries WHERE school=? AND subject=? AND kind=json_extract(?,'$') AND recipient=? ORDER BY rowid",
               &[school.as_str(),p.subject_id.as_str(),&encode(&p.kind)?,p.actor_id.as_str()])
        } else {
            self.query(
                "SELECT doc FROM message_deliveries WHERE school=? ORDER BY rowid",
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
        let unread_count=self.query("SELECT CAST(count(*) AS TEXT) AS doc FROM message_deliveries
            WHERE school=? AND subject=? AND kind=json_extract(?,'$') AND recipient=?
            AND coalesce(doc->>'$.eventKey','')<>'conversation.message' AND doc->>'$.status'<>'read'",&args)?.pop().ok_or(Error::Storage)?;
        let (at, id) = cursor
            .map(|(at, id)| (at.to_rfc3339_opts(SecondsFormat::Millis, true), id))
            .unwrap_or_default();
        let size = (limit + 1).to_string();
        args.extend([at.as_str(), id.as_str(), size.as_str()]);
        let mut items=self.query("SELECT json_object('id',id,'title',doc->>'$.title','preview',substr(doc->>'$.body',1,320),
            'status',doc->>'$.status','at',substr(sent,1,length(sent)-1)||'000Z') AS doc FROM message_deliveries
            WHERE school=?1 AND subject=?2 AND kind=json_extract(?3,'$') AND recipient=?4
            AND coalesce(doc->>'$.eventKey','')<>'conversation.message'
            AND (?5='' OR (sent,id)<(?5,?6))
            ORDER BY sent DESC,id DESC LIMIT CAST(?7 AS INTEGER)",&args)?;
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
            "UPDATE message_deliveries SET doc=? WHERE id=? AND school=?",
            &[
                &encode(message)?,
                &message.summary.id,
                message.summary.school_id.as_str(),
            ],
        )?;
        self.delivery_changed(&message.summary.id)
    }
}
