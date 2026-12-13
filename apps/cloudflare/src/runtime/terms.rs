use super::*;
use edaya_identity::{domain::Fault, services::crypto::sha};
use scraper::{ElementRef, Html, Selector};
use serde_json::json;
type Answer<T> = std::result::Result<T, Fault>;
const DOWN: Fault = Fault(503, "terms_unavailable");
thread_local! {static CACHE:RefCell<Option<(i64,Value)>>=const{RefCell::new(None)};}
fn extract(source: &str, locale: &str, url: &str) -> Answer<Value> {
    if !source.to_lowercase().contains("</main>") {
        return Err(DOWN);
    }
    let page = Html::parse_document(source);
    if page.root_element().attr("lang").is_some_and(|l| {
        !l.split('-')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case(locale)
    }) {
        return Err(DOWN);
    }
    let main = page
        .select(&Selector::parse("main.legal").map_err(|_| DOWN)?)
        .next()
        .ok_or(DOWN)?;
    let mut sections = vec![];
    let mut title = String::new();
    let mut heading = String::new();
    let mut paragraphs: Vec<String> = vec![];
    let mut subtitle = false;
    for el in main.select(&Selector::parse("h1,h2,h3,h4,p,li,blockquote").map_err(|_| DOWN)?) {
        if el.ancestors().filter_map(ElementRef::wrap).any(|v| {
            matches!(
                v.value().name(),
                "script"
                    | "footer"
                    | "header"
                    | "nav"
                    | "form"
                    | "style"
                    | "template"
                    | "li"
                    | "blockquote"
            ) || v.value().classes().any(|k| k == "legal-back")
        }) {
            continue;
        }
        let mut line = String::new();
        for n in el.descendants() {
            if n.ancestors().filter_map(ElementRef::wrap).any(|v| {
                matches!(
                    v.value().name(),
                    "script" | "style" | "template" | "button" | "svg"
                )
            }) {
                continue;
            }
            if let Some(t) = n.value().as_text() {
                line.push_str(t)
            }
            if let Some(link) = ElementRef::wrap(n) {
                if link.value().name() == "br" {
                    line.push(' ')
                }
                if link.value().name() == "a"
                    && let Some(href) = link.attr("href")
                    && let Ok(link) = worker::Url::parse(url).and_then(|u| u.join(href))
                    && matches!(link.scheme(), "https" | "http" | "mailto")
                    && link.username().is_empty()
                    && link.password().is_none()
                {
                    line.push_str(&format!("({link}) "));
                }
            }
        }
        let text = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            continue;
        }
        let tag = el.value().name();
        if tag.starts_with('h') {
            if !paragraphs.is_empty() {
                sections.push(json!({"heading":heading,"paragraphs":paragraphs}));
                paragraphs.clear()
            }
            if tag == "h1" && title.is_empty() {
                title = text.clone()
            }
            subtitle |= tag == "h2";
            heading = text;
        } else {
            paragraphs.push(text)
        }
    }
    if !paragraphs.is_empty() {
        sections.push(json!({"heading":heading,"paragraphs":paragraphs}))
    }
    if title.is_empty() || !subtitle || sections.is_empty() {
        return Err(DOWN);
    }
    let hash = sha(json!([locale, title, sections]).to_string());
    Ok(
        json!({"title":title,"sourceUrl":url,"locale":locale,"status":"published","sections":sections,"documentHash":hash}),
    )
}
async fn load(locale: &str, url: &str) -> Answer<Value> {
    let mut init = RequestInit::new();
    init.with_redirect(worker::RequestRedirect::Manual);
    let request = Request::new_with_init(url, &init).map_err(|_| DOWN)?;
    let mut r = worker::Fetch::Request(request)
        .send()
        .await
        .map_err(|_| DOWN)?;
    if r.status_code() != 200
        || !r
            .headers()
            .get("content-type")
            .ok()
            .flatten()
            .is_some_and(|s| s.contains("text/html"))
    {
        return Err(DOWN);
    }
    let mut stream = r.stream().map_err(|_| DOWN)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| DOWN)?;
        if bytes.len() + chunk.len() > 524288 {
            return Err(DOWN);
        }
        bytes.extend_from_slice(&chunk)
    }
    extract(std::str::from_utf8(&bytes).map_err(|_| DOWN)?, locale, url)
}
pub(super) async fn current(env: &Env, locale: &str) -> Answer<Value> {
    if !matches!(locale, "fr" | "en") {
        return Err(Fault(400, "invalid_request"));
    }
    if var(env, "AUTH_TERMS_MODE").as_deref() == Ok("off") {
        return Ok(json!({"enforced":false,"document":null}));
    }
    let now = now().timestamp_millis();
    if let Some(doc) = CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(t, _)| *t > now)
            .map(|(_, v)| v[locale].clone())
    }) {
        return Ok(json!({"enforced":true,"document":doc}));
    }
    let (mut fr, mut en) = futures_util::future::try_join(
        load("fr", "https://edayaplus.com/conditions-utilisation/"),
        load("en", "https://edayaplus.com/en/terms/"),
    )
    .await?;
    let version = format!(
        "live-{}",
        sha(format!(
            "{}:{}",
            fr["documentHash"].as_str().ok_or(DOWN)?,
            en["documentHash"].as_str().ok_or(DOWN)?
        ))
    );
    fr["version"] = json!(version);
    en["version"] = json!(version);
    let docs = json!({"fr":fr,"en":en});
    let selected = docs[locale].clone();
    CACHE.with(|c| c.replace(Some((now + 300000, docs))));
    Ok(json!({"enforced":true,"document":selected}))
}
pub(super) async fn accepted(env: &Env, body: &Value) -> Answer<Value> {
    let a = &body["termsAcceptance"];
    let doc = current(env, a["locale"].as_str().unwrap_or("fr")).await?;
    if doc["enforced"] == false {
        return Ok(Value::Null);
    }
    let d = &doc["document"];
    if a["accepted"] != true || a["locale"] != d["locale"] || a["version"] != d["version"] {
        return Err(Fault(400, "terms_acceptance_required"));
    }
    Ok(json!({"version":d["version"],"locale":d["locale"],"documentHash":d["documentHash"]}))
}
