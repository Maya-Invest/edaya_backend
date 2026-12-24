//! Meta callbacks have their own authentication. Never dispatch an identity action.
use super::*;
use ring::hmac;
use serde_json::json;

fn secret(env: &Env, key: &str) -> Option<String> {
    env.secret(key)
        .ok()
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
}

fn challenge(env: &Env, request: &Request) -> std::result::Result<Response, u16> {
    let expected = secret(env, "WHATSAPP_WEBHOOK_VERIFY_TOKEN").ok_or(503u16)?;
    let url = request.url().map_err(|_| 400u16)?;
    let param = |key: &str| {
        let mut values = url.query_pairs().filter(|(k, _)| k == key);
        let (_, value) = values.next()?;
        (values.next().is_none() && !value.trim().is_empty()).then_some(value)
    };
    let Some(code) = param("hub.challenge") else {
        return Err(403);
    };
    let token = param("hub.verify_token").ok_or(403u16)?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, expected.as_bytes());
    let tag = hmac::sign(&key, expected.as_bytes());
    if param("hub.mode").as_deref() != Some("subscribe")
        || hmac::verify(&key, token.as_bytes(), tag.as_ref()).is_err()
    {
        return Err(403);
    }
    Response::ok(code.into_owned()).map_err(|_| 503)
}

pub(super) async fn http(env: &Env, request: Request) -> Result<Response> {
    let result = match request.method() {
        Method::Get | Method::Post
            if secret(env, "WHATSAPP_APP_SECRET").is_none()
                || secret(env, "WHATSAPP_WEBHOOK_VERIFY_TOKEN").is_none()
                || scope(env).is_none() =>
        {
            Err(503)
        }
        Method::Get => challenge(env, &request),
        Method::Post => receive(env, request).await,
        _ => Err(405),
    };
    let mut response = match result {
        Ok(response) => response,
        Err(status) => Response::from_json(&json!({"success": false}))?.with_status(status),
    };
    response.headers_mut().set("Cache-Control", "no-store")?;
    Ok(response)
}

type Checked<T> = std::result::Result<T, u16>;

fn configured(env: &Env, key: &str) -> Option<String> {
    var(env, key)
        .ok()
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn signature(value: &str) -> Option<[u8; 32]> {
    let hex = value.strip_prefix("sha256=")?;
    if hex.len() != 64 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut signature = [0; 32];
    for (i, b) in signature.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(signature)
}

async fn receive(env: &Env, mut request: Request) -> Checked<Response> {
    let secret = secret(env, "WHATSAPP_APP_SECRET").ok_or(503u16)?;
    let scope = scope(env).ok_or(503u16)?;
    let tag = header(&request, "X-Hub-Signature-256")
        .as_deref()
        .and_then(signature)
        .ok_or(403u16)?;
    let mut stream = request.stream().map_err(|_| 400u16)?;
    let mut raw = Vec::new();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|_| 400u16)?;
        if raw.len() + bytes.len() > 3 * 1024 * 1024 {
            return Err(400);
        }
        raw.extend_from_slice(&bytes);
    }
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, &raw, &tag).map_err(|_| 403u16)?;
    let body: Value = serde_json::from_slice(&raw).map_err(|_| 400u16)?;
    let updates = parse(env, &scope, &key, &body)?;
    if !updates.is_empty() {
        let records = persist(env, Command::Apply { scope, updates })
            .await
            .map_err(|_| 503u16)?;
        let batch: edaya_sqlite::partition::whatsapp::Batch =
            serde_json::from_value(records).map_err(|_| 503u16)?;
        let mut retry = batch.retry;
        for receipt in batch.confirmations {
            let response = partition::send(
                env,
                Key::SchoolNotifications(receipt.school.as_str().to_owned()),
                partition::Command::WhatsappReceipt(receipt),
            )
            .await;
            retry |= !response.is_ok_and(|r| r.status_code() == 200);
        }
        if retry {
            return Err(503);
        }
    }
    Response::from_json(&json!({"success": true})).map_err(|_| 503)
}

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use edaya_sqlite::partition::whatsapp::{Attempt, Command, Scope, Source, Update};

fn scope(env: &Env) -> Option<Scope> {
    Some(Scope {
        account: configured(env, "WHATSAPP_BUSINESS_ACCOUNT_ID")?,
        number: configured(env, "WHATSAPP_PHONE_NUMBER_ID")?,
    })
}

fn digest(key: &hmac::Key, value: &str) -> String {
    URL_SAFE_NO_PAD.encode(hmac::sign(key, value.as_bytes()).as_ref())
}

fn text(v: &Value) -> Checked<&str> {
    v.as_str()
        .filter(|s| edaya_sqlite::partition::valid(s))
        .ok_or(400)
}
fn timestamp(v: &Value) -> Checked<i64> {
    v.as_i64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| *n > 0 && Instant::from_timestamp(*n, 0).is_some())
        .ok_or(400)
}
fn list(v: &Value) -> Checked<&Vec<Value>> {
    v.as_array().filter(|a| !a.is_empty()).ok_or(400)
}
fn parse(env: &Env, scope: &Scope, key: &hmac::Key, body: &Value) -> Checked<Vec<Update>> {
    if body["object"] != "whatsapp_business_account" {
        return Err(400);
    }
    let mut updates = vec![];
    for entry in list(&body["entry"])? {
        if text(&entry["id"])? != scope.account {
            return Err(403);
        }
        for change in list(&entry["changes"])? {
            let value = &change["value"];
            match text(&change["field"])? {
                "messages" => {
                    if text(&value["metadata"]["phone_number_id"])? != scope.number {
                        return Err(403);
                    }
                    // Incoming messages are outside the delivery subscription.
                    if value.get("statuses").is_none() && value["messages"].is_array() {
                        continue;
                    }
                    for status in list(&value["statuses"])? {
                        let recipient = text(&status["recipient_id"])?;
                        if !recipient.bytes().all(|c| c.is_ascii_digit()) {
                            return Err(400);
                        }
                        let event = text(&status["status"])?;
                        if !matches!(event, "sent" | "failed" | "delivered" | "read") {
                            continue;
                        }
                        updates.push(Update::Status {
                            recipient: digest(key, recipient),
                            id: text(&status["id"])?.into(),
                            timestamp: timestamp(&status["timestamp"])?,
                            status: event.into(),
                            reference: status
                                .get("biz_opaque_callback_data")
                                .map(text)
                                .transpose()?
                                .map(String::from),
                        });
                    }
                }
                "message_template_status_update" => {
                    let name = text(&value["message_template_name"])?;
                    let language = text(&value["message_template_language"])?;
                    let timestamp = timestamp(&entry["time"])?;
                    let status = match text(&value["event"])?.to_ascii_uppercase().as_str() {
                        "APPROVED" => "approved",
                        "PENDING" => "pending",
                        "REJECTED" => "rejected",
                        "PAUSED" => "paused",
                        "DISABLED" | "DELETED" => "disabled",
                        _ => "unknown",
                    };
                    if variants(env)
                        .map_err(|_| 503u16)?
                        .iter()
                        .any(|v| v["name"] == name && v["language"] == language)
                    {
                        updates.push(Update::Review {
                            name: name.into(),
                            language: language.into(),
                            status: status.into(),
                            timestamp,
                        });
                    }
                }
                _ => continue,
            }
        }
    }
    Ok(updates)
}

async fn persist(env: &Env, command: Command) -> Result<Value> {
    let mut result = partition::send(
        env,
        Key::DeliveryLimiter("whatsapp".into(), "primary".into()),
        partition::Command::Whatsapp(command),
    )
    .await?;
    if result.status_code() != 200 {
        return Err(dispatch::unavailable());
    }
    result.json().await
}

pub(super) async fn prepare(env: &Env, to: &str, mut source: Source) -> Result<String> {
    let secret = secret(env, "WHATSAPP_APP_SECRET").ok_or_else(dispatch::unavailable)?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    if let Source::Identity(challenge) = &mut source {
        *challenge = digest(&key, challenge);
    }
    let reference = edaya_sqlite::generate_id();
    persist(
        env,
        Command::Prepare(Attempt {
            scope: scope(env).ok_or_else(dispatch::unavailable)?,
            reference: reference.clone(),
            recipient: digest(&key, to.trim_start_matches('+')),
            source,
        }),
    )
    .await?;
    Ok(reference)
}

pub(super) async fn reject(env: &Env, reference: String) -> Result<()> {
    persist(env, Command::Reject(reference)).await.map(|_| ())
}

pub(super) async fn accept(env: &Env, reference: String, id: String) -> Result<String> {
    // Retry only the local commit. Once Graph accepts a request, failure
    // means an uncertain send, never a reason to send another message.
    let command = Command::Accept {
        reference,
        id: id.clone(),
    };
    if persist(env, command.clone()).await.is_err() {
        persist(env, command)
            .await
            .map_err(|_| dispatch::unavailable())?;
    }
    Ok(id)
}

fn variants(env: &Env) -> Result<Vec<Value>> {
    let mut variants = vec![];
    let mut add = |purpose: &str, key: &str, templates: &Value| {
        for locale in ["fr", "en"] {
            let template = &templates[locale];
            if template["name"].is_string() && template["language"].is_string() {
                variants.push(json!({"purpose":purpose,"key":key,"locale":locale,
                    "name":template["name"],"language":template["language"],"status":"unknown"}));
            }
        }
    };
    add(
        "otp",
        "otp",
        &providers::templates(env, "WHATSAPP_AUTH_TEMPLATES")?,
    );
    add(
        "invitation",
        "account_invitation",
        &providers::templates(env, "WHATSAPP_INVITATION_TEMPLATES")?,
    );
    let business = providers::templates(env, "WHATSAPP_BUSINESS_TEMPLATES")?;
    for (event, templates) in business.as_object().ok_or_else(dispatch::unavailable)? {
        add("business", event, templates);
    }
    Ok(variants)
}

pub(super) async fn availability(env: &Env) -> Result<Vec<Value>> {
    let Some(scope) = scope(env) else {
        return Ok(vec![]);
    };
    let rows = persist(env, Command::Reviews(scope.account)).await?;
    let reviews = rows.as_array().ok_or_else(dispatch::unavailable)?;
    let mut variants = variants(env)?;
    variants.retain(|v| v["purpose"] != "otp");
    for variant in &mut variants {
        if let Some(review) = reviews
            .iter()
            .find(|r| r["name"] == variant["name"] && r["language"] == variant["language"])
        {
            variant["status"] = review["status"].clone();
        }
    }
    Ok(variants)
}

pub(super) fn configured_for_sending(env: &Env) -> bool {
    scope(env).is_some()
        && secret(env, "WHATSAPP_WEBHOOK_VERIFY_TOKEN").is_some()
        && secret(env, "WHATSAPP_APP_SECRET").is_some()
        && secret(env, "WHATSAPP_ACCESS_TOKEN").is_some()
        && var(env, "WHATSAPP_API_VERSION").is_ok_and(|s| !s.trim().is_empty())
}
