use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize, Clone, Copy, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Pending,
    Sent,
    Failed,
    Read,
    Cancelled,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub school_id: SchoolId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announcement_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipient_kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recipient_id: Option<ActorId>,
    pub title: String,
    #[serde(default)]
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "people::optional_instant"
    )]
    pub sent_at: Option<Instant>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "people::optional_instant"
    )]
    pub read_at: Option<Instant>,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "serialize_instant")]
    pub updated_at: Instant,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(flatten)]
    pub summary: Summary,
    pub subject_id: SubjectId,
    pub body: String,
}
impl Message {
    pub fn belongs_to(&self, p: &Profile) -> bool {
        self.subject_id == p.subject_id
            && self.summary.school_id == p.school_id
            && self.summary.recipient_kind == Some(p.kind)
            && self.summary.recipient_id.as_ref() == Some(&p.actor_id)
    }
    pub fn mark_read(&mut self, now: Instant) -> bool {
        let s = &mut self.summary;
        if s.status == Status::Read {
            return false;
        }
        s.status = Status::Read;
        s.sent_at.get_or_insert(now);
        s.read_at = Some(now);
        s.updated_at = now;
        true
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Read {
    pub delivery_id: String,
    pub read_at: Option<Instant>,
}
#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub status: Status,
    pub at: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Email,
    Sms,
    Whatsapp,
    Push,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Confirmation {
    Read,
    ConfirmedDelivered,
    AcceptedOnly,
    Uncertain,
    Failed,
    Skipped,
    Pending,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub school_id: Option<SchoolId>,
    pub channel: Option<ChannelKind>,
    pub outcome: Option<Confirmation>,
    pub announcement_id: Option<String>,
    pub event_key: Option<String>,
    pub source_key: Option<String>,
    pub recipient_kind: Option<Kind>,
    pub recipient_id: Option<ActorId>,
    pub from: Option<Instant>,
    pub to: Option<Instant>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lookup {
    pub delivery_id: String,
    pub school_id: Option<SchoolId>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "serialize_instant")]
    pub updated_at: Instant,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub title: String,
    pub body: String,
    pub email_subject: Option<String>,
    pub email_body: Option<String>,
    pub sms_body: Option<String>,
    #[serde(default)]
    pub parameters: BTreeMap<String, String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub status: String,
    pub destination: Option<String>,
    pub provider_message_id: String,
    #[serde(serialize_with = "serialize_instant")]
    pub occurred_at: Instant,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub attempt_id: String,
    pub method: String,
    pub status: String,
    pub destination: Option<String>,
    pub provider_message_id: Option<String>,
    pub transport_status: Option<String>,
    pub reason: Option<String>,
    #[serde(serialize_with = "serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "serialize_instant")]
    pub updated_at: Instant,
    #[serde(default)]
    pub receipts: Vec<Receipt>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub subject_id: SubjectId,
    pub channel: String,
    pub method: Option<String>,
    pub status: String,
    pub provider_message_id: Option<String>,
    pub destination: Option<String>,
    pub transport_status: Option<String>,
    pub failure_reason: Option<String>,
    pub current_attempt_id: Option<String>,
    #[serde(default)]
    pub attempts: Vec<Attempt>,
}
#[derive(Serialize, Deserialize)]
pub struct Trail {
    pub job: Job,
    pub snapshot: Snapshot,
    pub channels: Vec<Channel>,
}
#[derive(Serialize, Deserialize)]
pub struct Delivery {
    pub message: Message,
    pub trail: Option<Trail>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub channel: ChannelKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    pub confirmation: Confirmation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
}
impl Channel {
    fn public_channel(&self) -> ChannelKind {
        if self.channel == "email" {
            ChannelKind::Email
        } else if self.channel == "push" || self.channel.starts_with("push:") {
            ChannelKind::Push
        } else if self.method.as_deref() == Some("whatsapp") {
            ChannelKind::Whatsapp
        } else {
            ChannelKind::Sms
        }
    }
    fn receipt_rank(&self) -> u8 {
        let current = self
            .attempts
            .iter()
            .find(|a| Some(&a.attempt_id) == self.current_attempt_id.as_ref())
            .or_else(|| self.attempts.last());
        self.transport_status
            .iter()
            .chain(current.and_then(|a| a.transport_status.as_ref()))
            .chain(
                current
                    .into_iter()
                    .flat_map(|a| a.receipts.iter().map(|r| &r.status)),
            )
            .map(|s| match s.as_str() {
                "read" => 4,
                "delivered" => 3,
                "failed" => 2,
                "sent" => 1,
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }
    pub fn outcome(&self) -> Outcome {
        use Confirmation::*;
        let channel = self.public_channel();
        let method = self.method.clone().or_else(|| match channel {
            ChannelKind::Push => Some("push".into()),
            ChannelKind::Email => Some("email".into()),
            _ => None,
        });
        let mut failure_code = None;
        let mut skip_reason = None;
        let confirmation = match self.status.as_str() {
            "cancelled" => {
                skip_reason = Some(
                    self.failure_reason
                        .clone()
                        .unwrap_or_else(|| "skipped".into()),
                );
                Skipped
            }
            "pending" => Pending,
            "failed" | "rejected" => {
                failure_code = Some(
                    self.failure_reason
                        .clone()
                        .unwrap_or_else(|| "NOTIFY_DELIVERY_FAILED".into()),
                );
                Failed
            }
            "sent" | "read" => match self.receipt_rank() {
                4 => Read,
                3 => ConfirmedDelivered,
                2 => {
                    failure_code = Some("PROVIDER_RECEIPT_FAILED".into());
                    Failed
                }
                _ => AcceptedOnly,
            },
            _ => {
                failure_code = Some(
                    self.failure_reason
                        .clone()
                        .unwrap_or_else(|| "DELIVERY_UNCERTAIN".into()),
                );
                Uncertain
            }
        };
        Outcome {
            channel,
            method,
            confirmation,
            failure_code,
            skip_reason,
        }
    }
    fn mask(&mut self) {
        self.destination = self.destination.as_deref().map(mask_contact);
        for attempt in &mut self.attempts {
            attempt.destination = attempt.destination.as_deref().map(mask_contact);
            for receipt in &mut attempt.receipts {
                receipt.destination = receipt.destination.as_deref().map(mask_contact);
            }
        }
    }
}
pub fn mask_contact(raw: &str) -> String {
    if let Some((user, domain)) = raw.rsplit_once('@')
        && let Some(c) = user.chars().next()
    {
        return format!("{c}•••@{domain}");
    }
    let tail = raw.char_indices().rev().nth(3).map_or(0, |(i, _)| i);
    format!("•••{}", &raw[tail..])
}
pub struct Inspection {
    pub delivery: Summary,
    pub trail: Option<Trail>,
    pub contacts_masked: bool,
}
impl Delivery {
    pub fn inspect(mut self, reveal: bool) -> Inspection {
        if let Some(t) = &mut self.trail {
            t.channels
                .retain(|c| c.subject_id == self.message.subject_id);
            if !reveal {
                for c in &mut t.channels {
                    c.mask()
                }
            }
        }
        let mut delivery = self.message.summary;
        if delivery.announcement_id.is_some() && delivery.event_key.is_none() {
            delivery.event_key = Some("announcement.published".into())
        }
        Inspection {
            delivery,
            trail: self.trail,
            contacts_masked: !reveal,
        }
    }
    pub fn outcomes(&self) -> Vec<Outcome> {
        self.trail
            .iter()
            .flat_map(|t| &t.channels)
            .filter(|c| c.subject_id == self.message.subject_id)
            .map(|c| c.outcome())
            .collect()
    }
}
pub struct Row {
    pub delivery: Summary,
    pub full: bool,
    pub outcomes: Vec<Outcome>,
}
pub struct Page {
    pub items: Vec<Row>,
    pub next_offset: Option<u32>,
}
