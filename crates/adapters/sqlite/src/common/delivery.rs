//! Delivery records shared by school and platform inspection.
use crate::{Sql, Store, common::encode};
use edaya_kernel::{
    Result,
    delivery::{
        Delivery, Filter,
        inspection::{DeliveryLookup, InspectionStore},
    },
};

pub(crate) fn seed(db: &impl Sql, row: &Delivery) -> Result<()> {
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

const DELIVERY: &str = "SELECT json_object('message', json(doc), 'trail', json(trail)) AS doc
                       FROM message_deliveries";

impl<D: Sql> DeliveryLookup for Store<D> {
    fn delivery(&self, id: &str) -> Result<Option<Delivery>> {
        Ok(self
            .query(&format!("{DELIVERY} WHERE id = ?"), &[id])?
            .pop())
    }
}

impl<D: Sql> InspectionStore for Store<D> {
    fn scan(&self, q: &Filter, offset: u32, limit: u32) -> Result<Vec<Delivery>> {
        // Include only requested predicates. In particular, equality on school
        // allows a direct seek in deliveries_in_school instead of a global scan.
        let kind = q.recipient_kind.as_ref().map(encode).transpose()?;
        let from = q.from.map(|at| at.to_rfc3339());
        let to = q.to.map(|at| at.to_rfc3339());
        let mut sql = DELIVERY.to_owned();
        let mut args = Vec::new();
        for (predicate, value) in [
            ("school = ?", q.school_id.as_ref().map(|id| id.as_str())),
            ("doc->>'$.announcementId' = ?", q.announcement_id.as_deref()),
            ("doc->>'$.eventKey' = ?", q.event_key.as_deref()),
            ("doc->>'$.sourceKey' = ?", q.source_key.as_deref()),
            ("kind = json_extract(?, '$')", kind.as_deref()),
            (
                "recipient = ?",
                q.recipient_id.as_ref().map(|id| id.as_str()),
            ),
            ("julianday(created) >= julianday(?)", from.as_deref()),
            ("julianday(created) <= julianday(?)", to.as_deref()),
        ] {
            if let Some(value) = value {
                sql.push_str(if args.is_empty() { " WHERE " } else { " AND " });
                sql.push_str(predicate);
                args.push(value);
            }
        }
        // Raw timestamps define API order, but the interval compares actual
        // instants. For a time-only query, seek the interval before sorting.
        let dates = usize::from(from.is_some()) + usize::from(to.is_some());
        sql.push_str(if dates != 0 && dates == args.len() {
            " ORDER BY +created DESC, id DESC"
        } else {
            " ORDER BY created DESC, id DESC"
        });
        sql.push_str(" LIMIT CAST(? AS INTEGER) OFFSET CAST(? AS INTEGER)");
        let limit = limit.to_string();
        let offset = offset.to_string();
        args.extend([limit.as_str(), offset.as_str()]);
        self.query(&sql, &args)
    }
}
