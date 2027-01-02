//! Outbound adapters. The disposable Worker can capture provider calls.
use super::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use domain::notifications::dispatch::{Acknowledgment, Send};
use edaya_sqlite::partition::whatsapp::Source;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde_json::json;

fn error() -> worker::Error {
    worker::Error::RustError("Delivery unavailable".into())
}
pub(super) fn failure(error: worker::Error) -> Acknowledgment {
    disposition(&error)
}
fn disposition(error: &worker::Error) -> Acknowledgment {
    use worker::Error::*;
    match error {
        RateLimitExceeded(_) | Json((_, 429)) => Acknowledgment::Retry,
        EmailRecipientSuppressed(_)
        | EmailRecipientNotAllowed(_)
        | DailyLimitExceeded(_)
        | Json((_, 400 | 401 | 403 | 404 | 422)) => Acknowledgment::Rejected,
        _ => Acknowledgment::Uncertain,
    }
}
fn field(v: &Value) -> Result<&str> {
    v.as_str().filter(|v| !v.is_empty()).ok_or_else(error)
}
pub(super) fn whatsapp_available(env: &Env) -> bool {
    #[cfg(feature = "local-fixtures")]
    if env.service("TEST_TRANSPORT").is_ok() {
        return true;
    }
    whatsapp::configured_for_sending(env)
}
pub(super) fn available(env: &Env) -> bool {
    #[cfg(feature = "local-fixtures")]
    if env.service("TEST_TRANSPORT").is_ok() {
        return true;
    }
    env.send_email("EMAIL").is_ok()
}
#[cfg(feature = "local-fixtures")]
pub(super) async fn fixture(env: &Env, path: &str, data: &Value) -> Result<Response> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_body(Some(data.to_string().into()));
    let req = Request::new_with_init(&format!("https://fixture.internal/{path}"), &init)?;
    let r = env.service("TEST_TRANSPORT")?.fetch_request(req).await?;
    if r.status_code() != 200 {
        return Err(worker::Error::Json((
            "Fixture refusal".into(),
            r.status_code(),
        )));
    }
    Ok(r)
}
// Keep the underlying error for existing non-OTP callers. Only the fixed
// stage crosses the OTP diagnostic boundary. Preparation defaults to config
// until we enter storage or hand the request to a provider.
struct SendError(&'static str, worker::Error);
type SendResult<T> = std::result::Result<T, SendError>;
impl From<worker::Error> for SendError {
    fn from(err: worker::Error) -> Self {
        Self("configuration", err)
    }
}
impl From<SendError> for worker::Error {
    fn from(err: SendError) -> Self {
        err.1
    }
}
fn provider_error(err: worker::Error) -> SendError {
    let stage = match disposition(&err) {
        Acknowledgment::Rejected => "provider_rejected",
        Acknowledgment::Retry => "provider_rate_limited",
        _ => "provider_uncertain",
    };
    SendError(stage, err)
}
async fn email(env: &Env, to: &str, title: &str, text: &str) -> SendResult<String> {
    let from = env.var("EMAIL_FROM")?.to_string();
    let sender = from
        .split_once('<')
        .and_then(|(_, s)| s.strip_suffix('>'))
        .unwrap_or(&from);
    if [sender, to, title].iter().any(|v| v.contains(['\r', '\n']))
        || to.contains([',', ';', '<', '>'])
    {
        return Err(error().into());
    }
    let mail = worker::SendEmailBuilder::builder(sender, to, title)
        .text(text)
        .build();
    env.send_email("EMAIL")?
        .send_with_builder(&mail)
        .await
        .map(|s| s.message_id())
        .map_err(|err| provider_error(err.into()))
}
pub(super) async fn post(url: &str, data: String, token: Option<&str>) -> Result<Value> {
    submit(post_request(url, data, token)?).await
}
fn post_request(url: &str, data: String, token: Option<&str>) -> Result<Request> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_redirect(worker::RequestRedirect::Manual)
        .with_body(Some(data.into()));
    let mut req = Request::new_with_init(url, &init)?;
    if let Some(token) = token {
        req.headers_mut()?
            .set("Authorization", &format!("Bearer {token}"))?;
        req.headers_mut()?.set("Content-Type", "application/json")?;
    } else {
        req.headers_mut()?
            .set("Content-Type", "application/x-www-form-urlencoded")?
    }
    Ok(req)
}
async fn submit(req: Request) -> Result<Value> {
    let mut response = worker::Fetch::Request(req).send().await?;
    if !(200..300).contains(&response.status_code()) {
        return Err(worker::Error::Json((
            "Provider refused request".into(),
            response.status_code(),
        )));
    }
    response.json().await
}
pub(super) fn templates(env: &Env, key: &str) -> Result<Value> {
    Ok(serde_json::from_str(&env.var(key)?.to_string())?)
}
async fn whatsapp(
    env: &Env,
    to: &str,
    template: &Value,
    params: Vec<String>,
    button: Option<&str>,
    source: Source,
) -> SendResult<String> {
    if !whatsapp::configured_for_sending(env) {
        return Err(error().into());
    }
    let version = env.var("WHATSAPP_API_VERSION")?.to_string();
    let number = env.var("WHATSAPP_PHONE_NUMBER_ID")?.to_string();
    if !number.bytes().all(|b| b.is_ascii_digit())
        || !version
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'v')
    {
        return Err(error().into());
    }
    let mut components = vec![
        json!({"type":"body","parameters":params.iter().map(|v|json!({"type":"text","text":v})).collect::<Vec<_>>()}),
    ];
    if let Some(value) = button {
        components.push(json!({"type":"button","sub_type":"url","index":"0","parameters":[{"type":"text","text":value}]}))
    }
    let name = field(&template["name"])?;
    let language = field(&template["language"])?;
    let access_token = env.secret("WHATSAPP_ACCESS_TOKEN")?.to_string();
    let reference = whatsapp::prepare(env, to, source)
        .await
        .map_err(|err| SendError("whatsapp_prepare", err))?;
    let msg = json!({"messaging_product":"whatsapp","type":"template","to":to.trim_start_matches('+'),"biz_opaque_callback_data":reference,"template":{"name":name,"language":{"code":language},"components":components}});
    let req = post_request(
        &format!("https://graph.facebook.com/{version}/{number}/messages"),
        msg.to_string(),
        Some(&access_token),
    )?;
    let result = match submit(req).await {
        Ok(result) => result,
        Err(err) => {
            // A timeout may hide an accepted send. Close only attempts
            // that the provider definitively refused or rate limited.
            if matches!(
                disposition(&err),
                Acknowledgment::Rejected | Acknowledgment::Retry
            ) {
                whatsapp::reject(env, reference)
                    .await
                    .map_err(|err| SendError("whatsapp_reject", err))?;
            }
            return Err(provider_error(err));
        }
    };
    let message_id = field(&result["messages"][0]["id"]).map_err(provider_error)?;
    whatsapp::accept(env, reference, message_id.into())
        .await
        .map_err(|err| SendError("whatsapp_accept", err))
}
pub(super) async fn code(
    env: &Env,
    b: &Value,
    report: impl Fn(&'static str),
) -> Result<&'static str> {
    if b["channel"] == "sms" {
        return Err(error());
    }
    let method = match b["kind"].as_str() {
        Some("email") => "email",
        Some("phone") => "whatsapp",
        _ => return Err(error()),
    };
    dispatch::pace(env, method, &edaya_sqlite::generate_id())
        .await
        .inspect_err(|_| report("pacing"))?;
    send_code(env, b).await.map_err(|SendError(stage, err)| {
        report(stage);
        err
    })
}
async fn send_code(env: &Env, b: &Value) -> SendResult<&'static str> {
    #[cfg(feature = "local-fixtures")]
    if env.service("TEST_TRANSPORT").is_ok() {
        fixture(env, "code", &json!(b))
            .await
            .map_err(provider_error)?;
        return Ok("accepted");
    }
    let to = field(&b["destination"])?;
    let code = field(&b["code"])?;
    let en = b["locale"] == "en";
    if b["kind"] == "email" {
        let title = match (b["purpose"] == "teacher", en) {
            (true, true) => "Your EDaya teacher sign-in code",
            (true, false) => "Votre code de connexion enseignant EDaya",
            (false, true) => "Your EDaya verification code",
            (false, false) => "Votre code de vérification EDaya",
        };
        let warning = if en {
            "Keep this code private."
        } else {
            "Ne communiquez ce code à personne."
        };
        email(env, to, title, &format!("{title}\n\n{code}\n\n{warning}")).await?;
    } else if b["kind"] == "phone" {
        let cfg = templates(env, "WHATSAPP_AUTH_TEMPLATES")?;
        whatsapp(
            env,
            to,
            &cfg[if en { "en" } else { "fr" }],
            vec![code.into()],
            Some(code),
            Source::Identity(field(&b["challenge"])?.into()),
        )
        .await?;
    } else {
        return Err(error().into());
    }
    Ok("accepted")
}
pub(super) async fn invite(env: &Env, m: &Value) -> Result<()> {
    if m["contactChannel"] == "phone" && m["phoneMethod"] != "whatsapp" {
        return Err(error());
    }
    let token = field(&m["token"])?;
    // The same suffix follows /invite/ in email and the approved WhatsApp base.
    // Administrative tokens stay in the fragment so only the client receives them.
    let link = if m["email"].is_string() {
        let role = if m["kind"] == "ownership-transfer" {
            "school-ownership"
        } else {
            "school-creation"
        };
        format!("{role}/link#token={token}")
    } else {
        format!("{}/{token}", field(&m["actorKind"])?)
    };
    #[cfg(feature = "local-fixtures")]
    if env.service("TEST_TRANSPORT").is_ok() {
        let mut captured = m.clone();
        captured["invitePath"] = Value::String(format!("/invite/{link}"));
        fixture(env, "invite", &captured).await?;
        return Ok(());
    }
    let origin = env.var("WEBAPP_ORIGIN")?.to_string();
    let en = m["locale"] == "en";
    let (to, title) = if let Some(email) = m["email"].as_str() {
        if m["kind"] == "ownership-transfer" {
            (
                email,
                if en {
                    "Accept school ownership"
                } else {
                    "Accepter la propriété d’une école"
                },
            )
        } else {
            (
                email,
                if en {
                    "Create your school on EDaya"
                } else {
                    "Créer votre école sur EDaya"
                },
            )
        }
    } else {
        let actor = field(&m["actorKind"])?;
        let to = field(&m["destination"])?;
        if m["contactChannel"] == "phone" {
            let cfg = templates(env, "WHATSAPP_INVITATION_TEMPLATES")?;
            let workspace = match (actor == "guardian", en) {
                (true, true) => "Family",
                (true, false) => "Famille",
                (false, true) => "work space",
                (false, false) => "de travail",
            };
            whatsapp(
                env,
                to,
                &cfg[if en { "en" } else { "fr" }],
                vec![
                    field(&m["inviteeName"])?.into(),
                    field(&m["schoolName"])?.into(),
                    workspace.into(),
                ],
                Some(&link),
                Source::Invitation(field(&m["invitationId"])?.into()),
            )
            .await?;
            return Ok(());
        }
        (
            to,
            if en {
                "Join your school on EDaya"
            } else {
                "Rejoindre votre école sur EDaya"
            },
        )
    };
    let school = m["schoolName"].as_str().unwrap_or("EDaya");
    email(
        env,
        to,
        title,
        &format!(
            "{school}\n\n{title}\n{origin}/invite/{link}\n\n{}",
            field(&m["expiresAt"])?
        ),
    )
    .await?;
    Ok(())
}
fn push_authorization(env: &Env) -> Result<(String, Request)> {
    let cfg: Value = serde_json::from_str(&env.secret("FCM_SERVICE_ACCOUNT_JSON")?.to_string())?;
    let project = field(&cfg["project_id"])?;
    if !project
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(error());
    }
    let key = field(&cfg["private_key"])?
        .lines()
        .filter(|s| !s.starts_with("-----"))
        .collect::<String>();
    let pair =
        RsaKeyPair::from_pkcs8(&STANDARD.decode(key).map_err(|_| error())?).map_err(|_| error())?;
    let at = now().timestamp();
    let oauth = "https://oauth2.googleapis.com/token";
    let claims = json!({"iss":field(&cfg["client_email"])?,"scope":"https://www.googleapis.com/auth/firebase.messaging","aud":oauth,"iat":at,"exp":at+3600});
    let input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let mut sig = vec![0; pair.public().modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &ring::rand::SystemRandom::new(),
        input.as_bytes(),
        &mut sig,
    )
    .map_err(|_| error())?;
    let request = post_request(
        oauth,
        format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={input}.{}",
            URL_SAFE_NO_PAD.encode(sig)
        ),
        None,
    )?;
    Ok((project.to_owned(), request))
}

async fn push(env: &Env, v: &Send) -> Result<Acknowledgment> {
    let Ok((project, authorization)) = push_authorization(env) else {
        return Ok(Acknowledgment::Rejected);
    };
    let response = match submit(authorization).await {
        Ok(response) => response,
        // Token acquisition cannot have submitted a message to FCM. Only
        // a definitive client error should stop the School's bounded retries.
        Err(worker::Error::Json((_, status)))
            if (300..500).contains(&status) && !matches!(status, 408 | 429) =>
        {
            return Ok(Acknowledgment::Rejected);
        }
        Err(_) => return Ok(Acknowledgment::Retry),
    };
    let Some(token) = response["access_token"]
        .as_str()
        .filter(|token| !token.is_empty() && token.bytes().all(|b| b.is_ascii_graphic()))
    else {
        return Ok(Acknowledgment::Retry);
    };
    let payload = json!({"message":{"token":v.destination,"notification":{"title":v.content.title,"body":v.content.body},"data":{"schoolId":v.school_id,"event":v.event,"route":v.route.as_deref().unwrap_or(""),"deliveryId":v.delivery_id}}});
    let Ok(request) = post_request(
        &format!("https://fcm.googleapis.com/v1/projects/{project}/messages:send"),
        payload.to_string(),
        Some(token),
    ) else {
        return Ok(Acknowledgment::Retry);
    };
    // From submission onward a lost response may hide an accepted send.
    let sent = submit(request).await?;
    Ok(Acknowledgment::Accepted {
        provider_message_id: field(&sent["name"])?.into(),
    })
}
pub(super) async fn deliver(env: &Env, v: &Send) -> Result<Acknowledgment> {
    if v.method == "sms" {
        return Ok(Acknowledgment::Rejected);
    }
    #[cfg(feature = "local-fixtures")]
    if env.service("TEST_TRANSPORT").is_ok() {
        fixture(env, "deliver", &json!(v)).await?;
        return Ok(Acknowledgment::Accepted {
            provider_message_id: v.attempt_id.clone(),
        });
    }
    let content = &v.content;
    let id = match v.method.as_str() {
        "email" => {
            email(
                env,
                &v.destination,
                content.email_subject.as_ref().unwrap_or(&content.title),
                &content.body,
            )
            .await?
        }
        "push" if v.provider.as_deref() == Some("fcm") => return push(env, v).await,
        "whatsapp" => {
            let templates = templates(env, "WHATSAPP_BUSINESS_TEMPLATES")?;
            let template = &templates[&v.event][content.language.as_deref().unwrap_or("fr")];
            let values = template["parameters"]
                .as_array()
                .ok_or_else(error)?
                .iter()
                .map(|k| content.parameters.get(field(k)?).cloned().ok_or_else(error))
                .collect::<Result<Vec<_>>>()?;
            whatsapp(
                env,
                &v.destination,
                template,
                values,
                None,
                Source::School {
                    school: v.school_id.clone(),
                    delivery: v.delivery_id.clone(),
                    attempt: v.attempt_id.clone(),
                },
            )
            .await?
        }
        _ => return Ok(Acknowledgment::Rejected),
    };
    Ok(Acknowledgment::Accepted {
        provider_message_id: id,
    })
}
pub(super) fn preview(env: &Env, context: Option<&Value>) -> Result<Value> {
    let ready = |channel: &str| match channel {
        "email" => env.send_email("EMAIL").is_ok(),
        "push" => env.secret("FCM_SERVICE_ACCOUNT_JSON").is_ok(),
        "whatsapp" => whatsapp_available(env),
        _ => false,
    };
    let Some(ctx) = context else {
        let mut adapters = vec![];
        for purpose in ["business", "invitation", "otp"] {
            for channel in ["email", "whatsapp", "sms", "push"] {
                if purpose != "business" && channel == "push" {
                    continue;
                }
                let configured = ready(channel);
                adapters.push(json!({"purpose":purpose,"channel":channel,"configured":configured,"healthy":configured,"recentRejections":0}))
            }
        }
        return Ok(json!({"adapters":adapters,"whatsappVariants":[]}));
    };
    let q: domain::communications::PreviewInput = serde_json::from_value(ctx["input"].clone())?;
    if !ready(&q.channel) {
        return Ok(json!({"available":false,"reason":"CHANNEL_UNAVAILABLE"}));
    }
    if q.event == "account_invitation" {
        let en = ctx["input"]["locale"] == "en";
        return Ok(
            json!({"available":true,"content":{"title":if en{"Join your school on EDaya"}else{"Rejoindre votre école sur EDaya"},"text":ctx["schoolName"]}}),
        );
    }
    if q.channel == "whatsapp" && templates(env, "WHATSAPP_BUSINESS_TEMPLATES")?[&q.event].is_null()
    {
        return Ok(json!({"available":false,"reason":"TEMPLATE_UNAVAILABLE"}));
    }
    let preview = domain::communications::PreviewInput::sample(
        q.event,
        q.locale,
        q.channel,
        field(&ctx["schoolName"])?.into(),
        field(&ctx["timeZone"])?.into(),
    )
    .map_err(|_| error())?;
    Ok(json!(preview))
}
