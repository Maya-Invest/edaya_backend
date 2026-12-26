use super::*;
use crate::common::{digest, encode};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub version: u8,
    pub source: Key,
    pub destination: Key,
    pub id: String,
    pub stream: String,
    pub correlation: String,
    pub generation: i64,
    pub serial: i64,
    pub payload: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub event: Event,
    pub claim: String,
    pub attempt: u32,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Applied,
    Duplicate,
    Gap(i64),
    Stale,
}

#[derive(Clone)]
pub enum DeliveryScope {
    Any,
    Correlation(String),
    Changes,
}

pub enum NextDelivery {
    Claimed(Box<Delivery>),
    InFlight,
    Deferred,
    Empty,
}

// The same stream heads drive background work, foreground waits and alarms.
macro_rules! next_head {
    ($filter:literal) => {
        concat!(
            include_str!("heads.sql"),
            "SELECT json_array(h.event,h.due,h.claim IS NOT NULL) AS doc FROM heads h ",
            $filter,
            " ORDER BY h.due,h.generation,h.serial,h.event LIMIT 1"
        )
    };
}

const ROW: &str = "SELECT json_array(destination,stream,generation,serial,correlation,json(payload),attempt) AS doc FROM object_outbox WHERE event=?";
type Row = (String, String, i64, i64, String, Value, u32);

impl<D: Sql> Partition<'_, D> {
    fn outgoing(&self, id: &str) -> Result<Option<(Event, u32)>> {
        self.one::<Row>(ROW, &[id])?
            .map(
                |(name, stream, generation, serial, correlation, payload, attempt)| {
                    Ok((
                        Event {
                            version: VERSION,
                            source: self.key.clone(),
                            destination: Key::parse(&name)?,
                            id: id.to_owned(),
                            stream,
                            generation,
                            serial,
                            correlation,
                            payload,
                        },
                        attempt,
                    ))
                },
            )
            .transpose()
    }

    /// Sequence allocation, receipt and domain writes must share the caller's transaction.
    pub fn enqueue(
        &self,
        destination: &Key,
        stream: &str,
        id: &str,
        correlation: &str,
        payload: &Value,
        at: i64,
    ) -> Result<Event> {
        self.key.check_peer(destination)?;
        if !valid(stream) || !valid(id) || !valid(correlation) {
            return Err(Error::Forbidden);
        }
        if let Some((old, _)) = self.outgoing(id)? {
            return if &old.destination == destination
                && old.stream == stream
                && old.correlation == correlation
                && &old.payload == payload
            {
                Ok(old)
            } else {
                Err(Error::Conflict(
                    "COMMAND_REPLAY_CONFLICT",
                    "Changed event".into(),
                ))
            };
        }
        let target = destination.name();
        self.db.execute("INSERT INTO object_heads VALUES(?,?,1,1) ON CONFLICT(destination,stream) DO UPDATE SET serial=serial+1",&[&target,stream])?;
        self.db.execute("INSERT INTO object_outbox(event,destination,stream,generation,serial,correlation,payload,due)
            SELECT ?,destination,stream,generation,serial,?,?,? FROM object_heads WHERE destination=? AND stream=?",
            &[id,correlation,&encode(payload)?,&at.to_string(),&target,stream])?;
        self.outgoing(id)?.map(|r| r.0).ok_or(Error::Storage)
    }

    pub fn claim(&self, now: i64) -> Result<Option<Delivery>> {
        match self.next_delivery(now, &DeliveryScope::Any)? {
            NextDelivery::Claimed(delivery) => Ok(Some(*delivery)),
            _ => Ok(None),
        }
    }

    /// Select and claim inside one owner transaction. A target can advance
    /// its own predecessors, never a successor or an independent stream.
    pub fn next_delivery(&self, now: i64, scope: &DeliveryScope) -> Result<NextDelivery> {
        let head: Option<(String, i64, i64)> = match scope {
            DeliveryScope::Any => self.one(next_head!(""), &[])?,
            DeliveryScope::Changes => self.one(next_head!("WHERE h.stream = ?"), &[ROWS])?,
            DeliveryScope::Correlation(id) => self.one(
                next_head!(
                    "JOIN object_outbox wanted
                    ON wanted.destination=h.destination AND wanted.stream=h.stream
                   AND wanted.generation=h.generation AND wanted.serial>=h.serial
                    WHERE wanted.correlation=? AND wanted.delivered IS NULL"
                ),
                &[id],
            )?,
        };
        let Some((id, due, claimed)) = head else {
            return Ok(NextDelivery::Empty);
        };
        if due > now {
            return Ok(if claimed == 1 {
                NextDelivery::InFlight
            } else {
                NextDelivery::Deferred
            });
        }
        let (event, attempt) = self.outgoing(&id)?.ok_or(Error::Storage)?;
        let claim = crate::generate_id();
        self.db.execute(
            "UPDATE object_outbox SET claim=?,attempt=attempt+1,due=? WHERE event=?",
            &[&claim, &now.saturating_add(30_000).to_string(), &id],
        )?;
        Ok(NextDelivery::Claimed(Box::new(Delivery {
            event,
            attempt: attempt + 1,
            claim,
        })))
    }
    pub fn acknowledge(&self, delivery: &Delivery, at: i64) -> Result<()> {
        self.db.execute(
            "UPDATE object_outbox SET delivered=?,claim=NULL,due=NULL WHERE event=? AND claim=?",
            &[&at.to_string(), &delivery.event.id, &delivery.claim],
        )
    }
    pub fn retry(&self, delivery: &Delivery, at: i64) -> Result<()> {
        let delay = (250_i64 << delivery.attempt.min(10)).min(60_000);
        self.db.execute(
            "UPDATE object_outbox SET claim=NULL,due=? WHERE event=? AND claim=?",
            &[
                &at.saturating_add(delay).to_string(),
                &delivery.event.id,
                &delivery.claim,
            ],
        )
    }
    pub fn replay(&self, delivery: &Delivery, missing: i64, at: i64) -> Result<()> {
        let e = &delivery.event;
        if missing < 1 || missing >= e.serial {
            return Err(Error::Forbidden);
        }
        self.db.execute("UPDATE object_outbox SET delivered=NULL,due=? WHERE destination=? AND stream=? AND generation=? AND serial=? AND claim IS NULL AND EXISTS (SELECT 1 FROM object_outbox WHERE event=? AND claim=?)",
            &[&at.to_string(),&e.destination.name(),&e.stream,&e.generation.to_string(),&missing.to_string(),&e.id,&delivery.claim])?;
        self.retry(delivery, at)
    }
    pub fn cursor(&self, source: &Key, stream: &str) -> Result<Option<(i64, i64, i64)>> {
        self.one("SELECT json_array(generation,serial,required) AS doc FROM object_inbox WHERE source=? AND stream=?", &[&source.name(),stream])
    }
    pub fn caught_up(&self, source: &Key, stream: &str) -> Result<bool> {
        Ok(self
            .cursor(source, stream)?
            .is_some_and(|(_, serial, required)| serial >= required))
    }
    /// Install a consistent snapshot, keeping newer events and restrictions intact.
    pub fn snapshot(
        &self,
        source: &Key,
        stream: &str,
        generation: i64,
        serial: i64,
        rows: &Value,
    ) -> Result<()> {
        self.key.check_peer(source)?;
        if generation < 1 || serial < 0 || !rows.is_object() || !valid(stream) {
            return Err(Error::Forbidden);
        }
        if let Some((g, last, needed)) = self.cursor(source, stream)?
            && (generation < g || (generation == g && (serial < last || serial < needed)))
        {
            return Err(Error::Forbidden);
        }
        let name = source.name();
        self.db.execute(
            "DELETE FROM object_views WHERE source=? AND stream=?",
            &[&name, stream],
        )?;
        self.store_view(&name, stream, rows)?;
        self.db.execute(
            "INSERT OR REPLACE INTO object_inbox VALUES(?1,?2,?3,?4,?4)",
            &[&name, stream, &generation.to_string(), &serial.to_string()],
        )
    }
    fn store_view(&self, name: &str, stream: &str, payload: &Value) -> Result<()> {
        for (resource, body) in payload.as_object().ok_or(Error::Forbidden)? {
            if !valid(resource) {
                return Err(Error::Forbidden);
            }
            if body.is_null() {
                self.db.execute(
                    "DELETE FROM object_views WHERE source=? AND stream=? AND resource=?",
                    &[name, stream, resource],
                )?;
            } else {
                self.db.execute(
                    "INSERT OR REPLACE INTO object_views VALUES(?,?,?,?)",
                    &[name, stream, resource, &encode(body)?],
                )?;
            }
        }
        Ok(())
    }
    pub fn receive(&self, event: &Event) -> Result<Outcome> {
        self.receive_with(event, |_, e| {
            self.store_view(&e.source.name(), &e.stream, &e.payload)
        })
    }
    pub fn receive_with(
        &self,
        event: &Event,
        apply: impl FnOnce(&D, &Event) -> Result<()>,
    ) -> Result<Outcome> {
        let e = event;
        self.key.check_peer(&e.source)?;
        if e.version != VERSION
            || e.destination != *self.key
            || e.serial < 1
            || !valid(&e.stream)
            || !valid(&e.correlation)
            || !valid(&e.id)
        {
            return Err(Error::Forbidden);
        }
        let name = e.source.name();
        let (generation, serial, _) = self.cursor(&e.source, &e.stream)?.unwrap_or((1, 0, 0));
        if e.generation != generation {
            return Ok(Outcome::Stale);
        }
        let hash = digest(e)?;
        if let Some(prior) = self
            .db
            .documents(
                "SELECT digest AS doc FROM object_receipts WHERE source=? AND event=?",
                &[&name, &e.id],
            )?
            .first()
        {
            return if prior == &hash {
                Ok(Outcome::Duplicate)
            } else {
                Err(Error::Forbidden)
            };
        }
        if e.serial <= serial {
            return Ok(Outcome::Stale);
        }
        let position = e.serial.to_string();
        if e.serial != serial + 1 {
            self.db.execute("INSERT INTO object_inbox VALUES(?,?,1,0,?) ON CONFLICT(source,stream) DO UPDATE SET required=max(required,excluded.required)", &[&name,&e.stream,&position])?;
            return Ok(Outcome::Gap(serial + 1));
        }
        apply(self.db, e)?;
        self.db.execute(
            "INSERT INTO object_receipts VALUES(?,?,?)",
            &[&name, &e.id, &hash],
        )?;
        self.db.execute("INSERT INTO object_inbox VALUES(?1,?2,1,?3,?3) ON CONFLICT(source,stream) DO UPDATE SET serial=excluded.serial,required=max(required,excluded.serial)", &[&name,&e.stream,&position])?;
        Ok(Outcome::Applied)
    }
}
