//! A queued delivery contains immutable wording and the data needed to recheck
//! authorization. Device tokens are resolved for each attempt and never archived.
use crate::domain::notifications::delivery;
use crate::domain::{
    communications::{self, Locale},
    notifications::{
        delivery::*,
        messaging::{Account, Method, Primary, Settings, Source},
    },
    *,
};
use edaya_kernel::policy::{Channel as Medium, Effective};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone)]
pub enum Scope {
    Student(StudentId),
    Announcement(Option<YearId>),
    Conversation(String),
    Correction(ClassId, String),
    Feedback(String),
    Reminder(String),
}
#[derive(Serialize, Deserialize)]
pub struct Context {
    pub scope: Scope,
    pub snapshot: Snapshot,
}
impl Context {
    pub fn new(
        scope: Scope,
        locale: Locale,
        message: &Message,
        vars: &BTreeMap<&str, String>,
    ) -> Self {
        let event = message
            .summary
            .event_key
            .as_deref()
            .unwrap_or("announcement.published");
        let mut snapshot = communications::snapshot(event, locale, message, vars);
        if message.summary.announcement_id.is_some()
            && let Ok(copy) = communications::render_inbox(event, locale, vars)
        {
            snapshot.title = copy.title;
            snapshot.body = copy.text;
        }
        Self { scope, snapshot }
    }
}
#[derive(Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub account: Account,
    pub at: Option<Instant>,
    pub version: u32,
}
#[derive(Deserialize)]
pub struct Device {
    pub provider: String,
    pub installation: String,
    pub token: String,
}
pub struct Contacts {
    pub policy: Effective,
    pub preferences: Option<Settings>,
    pub primary: Primary,
}
pub struct Channels {
    pub email: Option<String>,
    pub phone: Option<(String, Medium)>,
    pub push: bool,
}
impl Contacts {
    pub fn resolve(
        self,
        account: &Account,
        event: &str,
        catalog: &communications::Settings,
        profile_push: bool,
    ) -> Channels {
        let Contacts {
            policy,
            preferences,
            primary,
        } = self;
        let managed = matches!(account.kind, Kind::Guardian | Kind::Teacher);
        let explicit = event == "announcement.published";
        let enabled = |medium| {
            policy.active
                && account.school_id == policy.school_id
                && account.school_id == catalog.school_id
                && policy.allowed_channels.contains(&medium)
                && policy.notifications.as_ref().is_none_or(|p| {
                    p.enabled.contains(&medium) && (explicit || p.preferred == Some(medium))
                })
        };
        let switches = catalog.channels(event);
        let push = managed
            && preferences
                .as_ref()
                .map_or(profile_push, |p| p.push_enabled)
            && enabled(Medium::Push)
            && switches.is_none_or(|s| s.enable_push);
        let settings = preferences.unwrap_or_default();
        let email = if switches.is_some_and(|s| s.enable_email)
            && enabled(Medium::Email)
            && settings.email_enabled
        {
            if settings.email_source == Source::Custom {
                settings.custom_email
            } else {
                primary.email
            }
        } else {
            None
        };
        let methods = catalog.phone_policy.as_ref().map(|p| &p.business);
        let from_school = |m| match m {
            communications::Method::Sms => Medium::Sms,
            communications::Method::Whatsapp => Medium::Whatsapp,
        };
        let method = match settings.phone_method {
            Method::Sms => Some(Medium::Sms),
            Method::Whatsapp => Some(Medium::Whatsapp),
            Method::SchoolDefault => policy
                .notifications
                .as_ref()
                .and_then(|p| p.preferred)
                .filter(|v| !explicit && matches!(v, Medium::Sms | Medium::Whatsapp))
                .or_else(|| methods.map_or(Some(Medium::Sms), |p| p.default.map(from_school))),
        };
        let phone = if switches.is_some_and(|s| s.enable_sms)
            && settings.phone_enabled
            && let Some(m) = method
            && enabled(m)
            && methods.is_none_or(|p| p.allowed.iter().copied().map(from_school).any(|a| a == m))
        {
            let number = if settings.phone_source == Source::Custom {
                settings.custom_phone
            } else {
                primary.phone
            };
            number.map(|n| (n, m))
        } else {
            None
        };
        Channels { email, phone, push }
    }
}
pub struct Target {
    pub key: String,
    pub method: String,
    pub address: String,
    pub provider: Option<String>,
}
impl Channels {
    pub fn targets(self, devices: Vec<Device>) -> Vec<Target> {
        let mut v = Vec::new();
        if let Some(address) = self.email {
            v.push(Target {
                key: "email".into(),
                method: "email".into(),
                address,
                provider: None,
            })
        }
        if let Some((address, medium)) = self.phone {
            let method = if medium == Medium::Whatsapp {
                "whatsapp"
            } else {
                "sms"
            };
            v.push(Target {
                key: "sms".into(),
                method: method.into(),
                address,
                provider: None,
            })
        }
        if self.push {
            for d in devices {
                v.push(Target {
                    key: format!("push:{}:{}", d.provider, d.installation),
                    method: "push".into(),
                    address: d.token,
                    provider: Some(d.provider),
                })
            }
        }
        v
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Send {
    pub delivery_id: String,
    pub school_id: SchoolId,
    pub event: String,
    pub attempt_id: String,
    pub idempotency_key: String,
    pub method: String,
    pub provider: Option<String>,
    pub destination: String,
    pub content: Snapshot,
    pub route: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "status",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Acknowledgment {
    Accepted { provider_message_id: String },
    Delivered { provider_message_id: String },
    Rejected,
    Retry,
    Uncertain,
}
pub fn pending(v: &Message, snapshot: Snapshot, at: Instant) -> Trail {
    Trail {
        job: Job {
            status: "pending".into(),
            failure_reason: None,
            created_at: v.summary.created_at,
            updated_at: at,
        },
        snapshot,
        channels: vec![],
    }
}
pub fn init(subject: &SubjectId, t: &Target) -> Channel {
    Channel {
        subject_id: subject.clone(),
        channel: t.key.clone(),
        method: Some(t.method.clone()),
        status: "pending".into(),
        provider_message_id: None,
        destination: None,
        transport_status: None,
        failure_reason: None,
        current_attempt_id: None,
        attempts: vec![],
    }
}
pub fn begin(channel: &mut Channel, id: String, t: &Target, at: Instant) -> String {
    channel.method = Some(t.method.clone());
    channel.status = "sending".into();
    channel.failure_reason = None;
    channel.current_attempt_id = Some(id.clone());
    channel.destination = (t.provider.is_none()).then(|| t.address.clone());
    channel.attempts.push(Attempt {
        attempt_id: id.clone(),
        method: t.method.clone(),
        status: "sending".into(),
        destination: channel.destination.clone(),
        provider_message_id: None,
        transport_status: None,
        reason: None,
        created_at: at,
        updated_at: at,
        receipts: vec![],
    });
    id
}
pub fn record(channel: &mut Channel, outcome: Acknowledgment, now: Instant) -> Result<()> {
    use Acknowledgment::*;
    let count = channel.attempts.len();
    let current = channel.attempts.last_mut().ok_or(Error::Storage)?;
    let delivered = matches!(&outcome, Delivered { .. });
    let (status, reason) = match outcome {
        Accepted {
            provider_message_id: id,
        }
        | Delivered {
            provider_message_id: id,
        } if !id.trim().is_empty() && id.len() <= 512 => {
            if delivered {
                current.receipts.push(Receipt {
                    status: "delivered".into(),
                    destination: current.destination.clone(),
                    provider_message_id: id.clone(),
                    occurred_at: now,
                });
                channel.transport_status = Some("delivered".into());
                current.transport_status = channel.transport_status.clone();
            }
            channel.provider_message_id = Some(id.clone());
            current.provider_message_id = Some(id);
            ("sent", None)
        }
        Retry if count < 4 => ("pending", Some("PROVIDER_TEMPORARY_FAILURE")),
        Retry | Rejected => ("failed", Some("NOTIFY_DELIVERY_FAILED")),
        _ => ("uncertain", Some("DELIVERY_UNCERTAIN")),
    };
    current.status = if status == "pending" {
        "failed"
    } else {
        status
    }
    .into();
    current.reason = reason.map(str::to_owned);
    current.updated_at = now;
    channel.status = status.into();
    channel.failure_reason = current.reason.clone();
    Ok(())
}
pub fn conclude(row: &mut Delivery, now: Instant) -> Result<()> {
    let trail = row.trail.as_mut().ok_or(Error::Storage)?;
    let summary = &mut row.message.summary;
    let job = &mut trail.job;
    job.updated_at = now;
    let has = |s| trail.channels.iter().any(|v| v.status == s);
    job.status = if has("sending") {
        "sending"
    } else if has("pending") {
        "pending"
    } else if has("uncertain") || has("failed") {
        "failed"
    } else if has("sent") {
        "sent"
    } else {
        "cancelled"
    }
    .into();
    job.failure_reason = if has("uncertain") {
        Some("DELIVERY_UNCERTAIN".into())
    } else {
        trail
            .channels
            .iter()
            .find(|c| c.status == "failed")
            .and_then(|c| c.failure_reason.clone())
    };
    if let Some(sent) = trail.channels.iter().find(|c| c.status == "sent") {
        summary.sent_at.get_or_insert(now);
        summary.provider_message_id = sent.provider_message_id.clone();
    }
    if summary.status != delivery::Status::Read {
        summary.status = if has("sent") {
            delivery::Status::Sent
        } else if job.status == "failed" {
            delivery::Status::Failed
        } else if job.status == "cancelled" {
            delivery::Status::Cancelled
        } else {
            delivery::Status::Pending
        };
        summary.failure_reason = job.failure_reason.clone();
        summary.updated_at = now;
    }
    Ok(())
}
