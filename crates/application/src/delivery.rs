//! Provider attempts are outside replayable SQL. A missing provider answer
//! can only be reconciled, never converted into a confirmed throttle.
use edaya_school::domain::notifications::dispatch::{Acknowledgment, Send};
use serde_json::Value;
pub trait DeliveryQuota {
    async fn reserve(&self, method: &str, attempt: Option<&str>) -> bool;
}
pub trait DeliveryProvider: DeliveryQuota {
    type Error;
    async fn send(&self, send: &Send) -> Acknowledgment;
    async fn finish(
        &self,
        delivery: String,
        attempt: String,
        outcome: Acknowledgment,
    ) -> Result<(), Self::Error>;
}
pub async fn deliver<P: DeliveryProvider>(
    provider: &P,
    send: Option<Send>,
) -> Result<&'static str, P::Error> {
    let Some(send) = send else { return Ok("stale") };
    // A queued SMS can outlive an earlier channel choice. A disabled
    // transport is a terminal rejection, even when it has no quota binding.
    let outcome = if send.method == "sms" {
        Acknowledgment::Rejected
    } else if provider.reserve(&send.method, Some(&send.attempt_id)).await {
        provider.send(&send).await
    } else {
        Acknowledgment::Retry
    };
    let status = match outcome {
        Acknowledgment::Retry => "retry_scheduled",
        Acknowledgment::Uncertain => "uncertain",
        Acknowledgment::Rejected => "rejected",
        _ => "sent",
    };
    provider
        .finish(send.delivery_id, send.attempt_id, outcome)
        .await?;
    Ok(status)
}
#[derive(Debug, PartialEq, Eq)]
pub enum MailOutcome {
    Sent,
    Failed,
    Uncertain,
}
impl MailOutcome {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::Failed => "failed",
            Self::Uncertain => "uncertain",
        }
    }
}
pub trait InvitationProvider: DeliveryQuota {
    async fn send(&self, message: &Value) -> Result<(), Acknowledgment>;
    async fn delay(&self, seconds: u64);
}
pub async fn invite(host: &impl InvitationProvider, message: &Value) -> MailOutcome {
    let method = if message["contactChannel"] == "phone" {
        "whatsapp"
    } else {
        "email"
    };
    for attempt in 0..=1 {
        if !host.reserve(method, None).await {
            return MailOutcome::Failed;
        }
        match host.send(message).await {
            Ok(()) => return MailOutcome::Sent,
            Err(Acknowledgment::Retry) if attempt == 0 => host.delay(5).await,
            Err(Acknowledgment::Retry | Acknowledgment::Rejected) => return MailOutcome::Failed,
            Err(_) => return MailOutcome::Uncertain,
        }
    }
    MailOutcome::Failed
}

use edaya_platform::domain::{
    Effective,
    onboarding::invitation::{self, Receipt, Work},
};
use edaya_school::domain::{
    notifications::{
        dispatch::Contacts,
        messaging::{Primary, Settings},
    },
    onboarding::link::{self, Completion, Mail},
};

pub async fn contacts<E>(
    policy: Effective,
    preferences: impl AsyncFnOnce() -> Result<Option<Settings>, E>,
    primary: impl AsyncFnOnce() -> Result<Primary, E>,
) -> Result<Contacts, E> {
    let preferences = preferences().await?;
    let primary = if policy.active {
        primary().await?
    } else {
        Primary::default()
    };
    Ok(Contacts {
        policy,
        preferences,
        primary,
    })
}

pub async fn send_administration<E: From<serde_json::Error>>(
    provider: &impl InvitationProvider,
    work: Work,
    finish: impl AsyncFnOnce(Receipt) -> Result<(), E>,
) -> Result<&'static str, E> {
    let Work {
        id,
        version,
        message,
    } = work;
    let outcome = invite(provider, &serde_json::to_value(&message)?).await;
    let result = match outcome {
        MailOutcome::Sent => invitation::Delivery::Sent,
        MailOutcome::Failed => invitation::Delivery::Failed,
        MailOutcome::Uncertain => invitation::Delivery::Uncertain,
    };
    finish(Receipt {
        key: message.idempotency_key,
        id,
        version,
        result,
    })
    .await?;
    Ok(outcome.label())
}
pub async fn send_profile<E: From<serde_json::Error>>(
    provider: &impl InvitationProvider,
    id: String,
    mail: Option<Mail>,
    finish: impl AsyncFnOnce(Completion) -> Result<(), E>,
) -> Result<&'static str, E> {
    let Some(mail) = mail else { return Ok("stale") };
    let outcome = invite(provider, &serde_json::to_value(mail)?).await;
    let result = match outcome {
        MailOutcome::Sent => link::Delivery::Submitted,
        MailOutcome::Failed => link::Delivery::Failed,
        MailOutcome::Uncertain => link::Delivery::Uncertain,
    };
    finish(Completion { id, result }).await?;
    Ok(outcome.label())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Inspection {
    Configuration,
    Preview,
}

/// Resolve the authorized school sample before asking for provider availability.
pub async fn inspect<E: From<edaya_kernel::Error>>(
    operation: Inspection,
    authorize: impl AsyncFnOnce() -> Result<Value, E>,
    preview: impl FnOnce(Option<&Value>) -> Result<Value, E>,
) -> Result<Value, E> {
    let mut context = authorize().await?;
    let data = preview((operation == Inspection::Preview).then_some(&context))?;
    if operation == Inspection::Configuration {
        if !data["adapters"].is_array() || !data["whatsappVariants"].is_array() {
            return Err(edaya_kernel::Error::Storage.into());
        }
        context["availability"] = data;
        return Ok(context);
    }
    let mut result = context["input"].take();
    match data["available"].as_bool() {
        Some(true) if data["content"].is_object() => result["content"] = data["content"].clone(),
        Some(false) if data["reason"].is_string() => result["reason"] = data["reason"].clone(),
        _ => return Err(edaya_kernel::Error::Storage.into()),
    }
    result["available"] = data["available"].clone();
    Ok(result)
}

use edaya_school::domain::{
    communications::DeliveryMethods,
    notifications::{dispatch::Candidate, messaging::Account},
};

pub fn methods(mut configured: DeliveryMethods, available: bool) -> DeliveryMethods {
    configured.email = available;
    if !available {
        configured.business.clear();
        configured.invitation.clear();
    }
    configured
}
pub fn external_preview(channel: &Value, event: &Value) -> bool {
    channel != "inbox" && !(channel == "push" && event == "account_invitation")
}

/// No external work for a stale ticket. Recheck the candidate at reservation
/// and publish suppressed attempts immediately since no receipt will follow.
pub async fn claim<T, E>(
    candidate: Option<Candidate>,
    resolve: impl AsyncFnOnce(&Account) -> Result<(Contacts, T), E>,
    mut wake: impl AsyncFnMut(i64) -> Result<(), E>,
    reserve: impl AsyncFnOnce(Candidate, Contacts, T) -> Result<Option<Send>, E>,
    publish: impl AsyncFnOnce() -> Result<(), E>,
) -> Result<Option<Send>, E> {
    let Some(candidate) = candidate else {
        return Ok(None);
    };
    let (contacts, version) = resolve(&candidate.account).await?;
    wake(61_000).await?;
    let send = reserve(candidate, contacts, version).await?;
    if send.is_none() {
        wake(1000).await?;
        publish().await?;
    }
    Ok(send)
}
