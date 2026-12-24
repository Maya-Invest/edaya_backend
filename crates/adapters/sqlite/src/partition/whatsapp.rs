//! The provider account owns the attempt index. Never store a destination,
//! credential, content or raw webhook here. Timestamps are provider seconds.
use super::*;
use crate::common::encode;
use edaya_school::domain::{SchoolId, notifications::delivery::advances_receipt};
use serde_json::json;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Scope {
    pub account: String,
    pub number: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Identity(String),
    Invitation(String),
    School {
        school: SchoolId,
        delivery: String,
        attempt: String,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub scope: Scope,
    pub reference: String,
    pub recipient: String,
    pub source: Source,
}

#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    attempt: Attempt,
    status: String,
    id: Option<String>,
    timestamp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provisional: Option<Provisional>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ambiguous: bool,
}

#[derive(Serialize, Deserialize)]
struct Provisional {
    id: String,
    status: String,
    timestamp: i64,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Update {
    Review {
        name: String,
        language: String,
        status: String,
        timestamp: i64,
    },
    Status {
        id: String,
        recipient: String,
        reference: Option<String>,
        status: String,
        timestamp: i64,
    },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Command {
    Prepare(Attempt),
    Reject(String),
    Accept { reference: String, id: String },
    Apply { scope: Scope, updates: Vec<Update> },
    Inspect(String),
    Reviews(String),
}

#[derive(Serialize, Deserialize)]
pub struct Batch {
    pub retry: bool,
    pub confirmations: Vec<Confirmation>,
}

#[derive(Serialize, Deserialize)]
pub struct Confirmation {
    pub school: SchoolId,
    pub delivery: String,
    pub attempt: String,
    pub id: String,
    pub status: String,
    pub timestamp: i64,
}

impl<D: Sql> Partition<'_, D> {
    pub fn whatsapp(&self, command: Command, now: i64) -> Result<Value> {
        if !matches!(self.key,Key::DeliveryLimiter(p,s) if p=="whatsapp" && s=="primary") {
            return Err(Error::Forbidden);
        }
        let cutoff = (now - 30 * 86400).to_string();
        match command {
            Command::Prepare(attempt) => {
                self.db.execute("DELETE FROM whatsapp_attempts WHERE reference IN
                    (SELECT reference FROM whatsapp_attempts WHERE created<? ORDER BY created LIMIT 100)",&[&cutoff])?;
                let record = Record {
                    attempt,
                    status: "sending".into(),
                    id: None,
                    timestamp: None,
                    provisional: None,
                    ambiguous: false,
                };
                self.db.execute(
                    "INSERT INTO whatsapp_attempts(reference,created,doc) VALUES(?,?,?)",
                    &[
                        &record.attempt.reference,
                        &now.to_string(),
                        &encode(&record)?,
                    ],
                )?;
            }
            Command::Reject(reference) => {
                self.db.execute(
                    "UPDATE whatsapp_attempts SET doc=json_set(
                    json_remove(doc,'$.provisional','$.ambiguous'),'$.status','rejected')
                    WHERE reference=? AND message IS NULL",
                    &[&reference],
                )?;
            }
            Command::Accept { reference, id } => {
                if !valid(&id) {
                    return Err(Error::Storage);
                }
                // Repeating a provider acknowledgement after a lost reply
                // cannot change the id or reset a receipt already applied.
                self.one::<i64>(
                    "UPDATE whatsapp_attempts SET doc=CASE WHEN message IS NULL
                      THEN json_set(json_remove(doc,'$.provisional','$.ambiguous'),
                         '$.id',?1,'$.status','accepted') ELSE doc END
                     WHERE reference=?2 AND (doc->>'$.status'='sending' OR message=?1) RETURNING '1' AS doc",
                    &[&id, &reference],
                )?
                .ok_or(Error::Storage)?;
                // A conflicting echo on a different attempt is never evidence
                // for that attempt once Graph has assigned this ID.
                self.db.execute(
                    "UPDATE whatsapp_attempts SET doc=json_set(
                    json_remove(doc,'$.provisional'),'$.ambiguous',json('true'))
                    WHERE message IS NULL AND doc->>'$.provisional.id'=?",
                    &[&id],
                )?;
            }
            Command::Reviews(account) => {
                return Ok(self.one("SELECT json_group_array(json_object('name',name,'language',language,'status',status,'timestamp',updated)) AS doc
                    FROM whatsapp_reviews WHERE account=?", &[&account])?.unwrap_or(json!([])));
            }
            Command::Inspect(reference) => {
                return Ok(self.one("SELECT json_remove(doc,'$.recipient') AS doc FROM whatsapp_attempts WHERE reference=? AND created>=?",
                    &[&reference,&cutoff])?.unwrap_or(Value::Null));
            }
            Command::Apply { scope, updates } => {
                let mut confirmations = vec![];
                let mut retry = false;
                for update in updates {
                    let (id, recipient, reference, status, timestamp) = match update {
                        Update::Review {
                            name,
                            language,
                            status,
                            timestamp,
                        } => {
                            self.db.execute("INSERT INTO whatsapp_reviews VALUES(?,?,?,?,?)
                                ON CONFLICT(account,name,language) DO UPDATE SET status=excluded.status,updated=excluded.updated
                                WHERE excluded.updated > whatsapp_reviews.updated",
                                &[&scope.account,&name,&language,&status,&timestamp.to_string()])?;
                            continue;
                        }
                        Update::Status {
                            id,
                            recipient,
                            reference,
                            status,
                            timestamp,
                        } => (id, recipient, reference, status, timestamp),
                    };
                    let record: Option<Record> = match &reference {
                        Some(r) => self.one(
                            "SELECT doc FROM whatsapp_attempts WHERE reference=? AND created>=?",
                            &[r, &cutoff],
                        )?,
                        None => self.one(
                            "SELECT doc FROM whatsapp_attempts WHERE message=? AND created>=?",
                            &[&id, &cutoff],
                        )?,
                    };
                    let Some(mut record) = record else {
                        // Without an echo the destination can signal a race, but
                        // it never identifies a message for a successful match.
                        if reference.is_none()
                            && self
                                .one::<i64>(
                                    "SELECT '1' AS doc FROM whatsapp_attempts
                             WHERE message IS NULL AND doc->>'$.recipient'=? AND created>=?
                             AND doc->>'$.status'='sending'
                             AND doc->>'$.scope.account'=? AND doc->>'$.scope.number'=? LIMIT 1",
                                    &[
                                        &recipient,
                                        &(now - 60).to_string(),
                                        &scope.account,
                                        &scope.number,
                                    ],
                                )?
                                .is_some()
                        {
                            retry = true;
                        }
                        continue;
                    };
                    if record.attempt.scope != scope || record.attempt.recipient != recipient {
                        continue;
                    }
                    let Some(bound) = &record.id else {
                        if record.status == "sending" && reference.is_some() {
                            self.provisional(
                                record,
                                Provisional {
                                    id,
                                    status,
                                    timestamp,
                                },
                            )?;
                            retry = true;
                        }
                        continue;
                    };
                    if bound != &id {
                        continue;
                    }
                    if advances_receipt(
                        &status,
                        timestamp,
                        record.timestamp.map(|t| (record.status.as_str(), t)),
                    ) {
                        record.status = status;
                        record.timestamp = Some(timestamp);
                        self.db.execute(
                            "UPDATE whatsapp_attempts SET doc=? WHERE reference=?",
                            &[&encode(&record)?, &record.attempt.reference],
                        )?;
                    }
                    // Return the latest state even on replay. A previous school
                    // write may have failed after the provider owner committed.
                    if let Source::School {
                        school,
                        delivery,
                        attempt,
                    } = record.attempt.source
                        && let Some(timestamp) = record.timestamp
                    {
                        confirmations.push(Confirmation {
                            school,
                            delivery,
                            attempt,
                            id,
                            status: record.status,
                            timestamp,
                        });
                    }
                }
                return Ok(json!(Batch {
                    retry,
                    confirmations
                }));
            }
        }
        Ok(Value::Null)
    }

    // Evidence for private inspection only. Only Graph's response may bind
    // the attempt and allow propagation on a subsequent signed retry.
    fn provisional(&self, mut record: Record, receipt: Provisional) -> Result<()> {
        if record.ambiguous
            || self
                .one::<i64>(
                    "SELECT '1' AS doc FROM whatsapp_attempts WHERE message=?",
                    &[&receipt.id],
                )?
                .is_some()
        {
            return Ok(());
        }
        let reference = &record.attempt.reference;
        let conflict = self
            .one::<i64>(
                "UPDATE whatsapp_attempts SET doc=json_set(doc,'$.ambiguous',json('true'))
             WHERE message IS NULL AND doc->>'$.provisional.id'=? AND reference<>?
             RETURNING '1' AS doc",
                &[&receipt.id, reference],
            )?
            .is_some();
        if conflict
            || record
                .provisional
                .as_ref()
                .is_some_and(|p| p.id != receipt.id)
        {
            record.ambiguous = true;
        } else if advances_receipt(
            &receipt.status,
            receipt.timestamp,
            record
                .provisional
                .as_ref()
                .map(|p| (p.status.as_str(), p.timestamp)),
        ) {
            record.provisional = Some(receipt);
        } else {
            return Ok(());
        }
        self.db.execute(
            "UPDATE whatsapp_attempts SET doc=? WHERE reference=?",
            &[&encode(&record)?, reference],
        )?;
        Ok(())
    }
}
