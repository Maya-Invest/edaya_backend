use crate::escape::escaped;
use serde_json::Value;
use std::borrow::Cow;

pub(super) fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

pub(super) fn text(v: &Value) -> Cow<'_, str> {
    match v {
        Value::Number(n) => Cow::Owned(n.to_string()),
        Value::String(t) => escaped(t),
        _ => Cow::Borrowed(""),
    }
}

pub(super) fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn image(out: &mut String, v: &Value) {
    let uri = s(v);
    if [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/webp;base64,",
    ]
    .iter()
    .any(|prefix| uri.starts_with(prefix))
    {
        // Leave room for the surrounding markup to avoid doubling a large photo buffer.
        out.reserve_exact(uri.len() + 512);
        out.push_str(r#"<img alt="" src=""#);
        out.push_str(&escaped(uri));
        out.push_str(r#"">"#);
    }
}

pub(super) fn average(v: &Value) -> String {
    let g = &v["grading"];
    let Some(score) = g["value"]
        .as_f64()
        .or(v["average"].as_f64())
        .or(v["overallAverage"].as_f64())
    else {
        return "—".into();
    };
    let places = g["decimalPlaces"].as_u64().unwrap_or(2).min(6) as usize;
    format!(
        "{score:.places$} / {} {}",
        g["maximum"].as_f64().unwrap_or(20.),
        text(&g["mention"]["code"])
    )
}

pub(super) fn signers(data: &Value, people: &Value) -> String {
    let mut out = String::new();
    for (i, person) in items(people).iter().enumerate() {
        if i != 0 {
            out.push_str(", ");
        }
        out.push_str(&text(&person["name"]));
        out.push(' ');
        let key = format!("teacher:{}", s(&person["teacherId"]));
        image(&mut out, &data["assets"][key]);
    }
    out
}
