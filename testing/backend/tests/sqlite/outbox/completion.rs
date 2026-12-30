use super::*;
use edaya_school::{
    domain::notifications::delivery::Delivery,
    ports::notifications::{DeliveryAttempts, DeliveryLookup, DeliveryReceipts},
    services::notifications::dispatch::{finish_attempt, whatsapp_receipt},
};
use std::cell::RefCell;

fn load(row: &RefCell<Value>, id: &str) -> Result<Option<Delivery>> {
    let item: Delivery =
        serde_json::from_value(row.borrow().clone()).map_err(|_| Error::Storage)?;
    Ok((item.message.summary.id == id).then_some(item))
}

struct Attempts {
    row: RefCell<Value>,
    next: Cell<Option<Instant>>,
}

impl DeliveryLookup for Attempts {
    fn delivery(&self, id: &str) -> Result<Option<Delivery>> {
        load(&self.row, id)
    }
}

impl DeliveryAttempts for Attempts {
    fn persist_attempt(&self, item: &Delivery, next: Option<Instant>) -> Result<()> {
        self.row.replace(json!(item));
        self.next.set(next);
        Ok(())
    }
}

#[edaya_foundation::scenario]
fn only_the_current_attempt_can_schedule_a_retry() -> Result<()> {
    let db = queued();
    let school = SchoolId::new("eden")?;
    let send = write(&db, |repo| {
        reserve(repo, repo.next_delivery()?.unwrap(), contacts(), at())
    })?
    .unwrap();
    let repo = Store::open(FixtureSql(&db), &school)?;
    let id = &send.delivery_id;
    let attempt = &send.attempt_id;
    let store = Attempts {
        row: RefCell::new(json!(repo.delivery(id)?.unwrap())),
        next: Cell::new(repo.next_delivery()?.unwrap().at),
    };
    let retry = |school: &SchoolId, id: &str, attempt: &str| {
        finish_attempt(&store, school, id, attempt, Acknowledgment::Retry, at())
    };
    assert!(!retry(&school, "missing", attempt)?);
    assert!(!retry(&SchoolId::new("other")?, id, attempt)?);
    assert!(!retry(&school, id, "stale")?);
    assert_eq!(store.next.get(), Some(at() + chrono::Duration::seconds(60)));
    assert!(retry(&school, id, attempt)?);
    assert_eq!(store.next.get(), Some(at() + chrono::Duration::seconds(10)));
    let row = store.delivery(id)?.unwrap();
    let trail = row.trail.unwrap();
    assert_eq!(trail.channels[0].status, "pending");
    assert_eq!(trail.channels[0].attempts[0].status, "failed");
    assert!(!retry(&school, id, attempt)?);
    Ok(())
}

struct Receipts(RefCell<Value>);

impl DeliveryLookup for Receipts {
    fn delivery(&self, id: &str) -> Result<Option<Delivery>> {
        load(&self.0, id)
    }
}

impl DeliveryReceipts for Receipts {
    fn persist_receipt(&self, item: &Delivery) -> Result<()> {
        self.0.replace(json!(item));
        Ok(())
    }
}

fn receipt(status: &str, seconds: i64) -> delivery::Receipt {
    delivery::Receipt {
        status: status.into(),
        provider_message_id: "wamid.1".into(),
        destination: None,
        occurred_at: at() + chrono::Duration::seconds(seconds),
    }
}

#[edaya_foundation::scenario]
fn whatsapp_receipts_advance_only_the_matching_attempt_in_order() -> Result<()> {
    let db = queued();
    let send = reserve_whatsapp(&db)?;
    let school = &send.school_id;
    let id = &send.delivery_id;
    let attempt = &send.attempt_id;
    assert!(write(&db, |repo| finish(
        repo,
        &send,
        Acknowledgment::Accepted {
            provider_message_id: "wamid.1".into(),
        },
        at()
    ))?);
    let repo = Store::open(FixtureSql(&db), school)?;
    let store = Receipts(RefCell::new(json!(repo.delivery(id)?.unwrap())));
    let apply = |school: &SchoolId, id: &str, attempt: &str, status: &str, seconds| {
        whatsapp_receipt(&store, school, id, attempt, receipt(status, seconds))
    };
    assert!(!apply(school, "missing", attempt, "read", 1)?);
    assert!(!apply(&SchoolId::new("other")?, id, attempt, "read", 1)?);
    assert!(!apply(school, id, "stale", "read", 1)?);
    assert!(apply(school, id, attempt, "delivered", 2)?);
    assert!(!apply(school, id, attempt, "delivered", 2)?);
    assert!(!apply(school, id, attempt, "read", 1)?);
    assert!(apply(school, id, attempt, "read", 3)?);
    let row = store.delivery(id)?.unwrap();
    assert_eq!(row.message.summary.status, delivery::Status::Sent);
    assert_eq!(row.outcomes()[0].confirmation, delivery::Confirmation::Read);
    assert_eq!(row.trail.unwrap().channels[0].attempts[0].receipts.len(), 2);
    Ok(())
}

#[edaya_foundation::scenario]
fn failed_delivery_publication_rolls_back_attempt_and_receipt_updates() -> Result<()> {
    let db = queued();
    let send = reserve_whatsapp(&db)?;
    let repo = Store::open(FixtureSql(&db), &send.school_id)?;
    let load = || repo.delivery(&send.delivery_id).map(Option::unwrap);
    let reserved = repo.next_delivery()?.unwrap();

    // The projection is the final write, after both the delivery and the outbox change.
    let fail = || {
        db.execute_batch(
            "CREATE TRIGGER reject_change BEFORE INSERT ON school_changes WHEN NEW.kind='delivery'
         BEGIN SELECT RAISE(ABORT,'projection unavailable'); END;",
        )
        .unwrap()
    };
    let recover = || db.execute_batch("DROP TRIGGER reject_change;").unwrap();
    let complete = || {
        write(&db, |repo| {
            finish(repo, &send, Acknowledgment::Uncertain, at())
        })
    };

    fail();
    assert_eq!(complete(), Err(Error::Storage));
    let pending = repo.next_delivery()?.unwrap();
    assert_eq!(
        (pending.version, pending.at),
        (reserved.version, reserved.at)
    );
    assert_eq!(load()?.trail.unwrap().channels[0].status, "sending");
    recover();
    assert!(complete()?);
    assert!(repo.next_delivery()?.is_none());
    assert_eq!(
        load()?.outcomes()[0].confirmation,
        delivery::Confirmation::Uncertain
    );

    let confirm = || {
        write(&db, |repo| {
            whatsapp_receipt(
                repo,
                &send.school_id,
                &send.delivery_id,
                &send.attempt_id,
                receipt("delivered", 2),
            )
        })
    };
    fail();
    assert_eq!(confirm(), Err(Error::Storage));
    assert_eq!(
        load()?.outcomes()[0].confirmation,
        delivery::Confirmation::Uncertain
    );
    assert!(repo.next_delivery()?.is_none());
    recover();
    assert!(confirm()?);
    assert_eq!(
        load()?.outcomes()[0].confirmation,
        delivery::Confirmation::ConfirmedDelivered
    );
    assert!(repo.next_delivery()?.is_none());
    Ok(())
}
