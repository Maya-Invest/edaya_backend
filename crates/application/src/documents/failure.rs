//! Explain a renderer failure to operators. Clients only see the stored code.
use serde_json::Value;
use std::{collections::BTreeSet, fmt};

const WITHHELD: &str = "withheld";
const LIMIT: usize = 200;

/// The step that failed and what the browser service said about it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RenderFailure {
    pub step: &'static str,
    pub status: Option<u16>,
    pub codes: Vec<i64>,
    pub reason: Option<String>,
}
impl RenderFailure {
    pub fn at(step: &'static str) -> Self {
        Self {
            step,
            ..Self::default()
        }
    }
    /// A provider can echo its input. Keep the message only if it shares no
    /// word with the document facts and carries no markup or escaped text.
    pub fn thrown(step: &'static str, message: &str, packet: &Value) -> Self {
        Self {
            reason: reason(message, packet),
            ..Self::at(step)
        }
    }
    pub fn refused(status: u16, body: &str, packet: &Value) -> Self {
        let parsed = serde_json::from_str::<Value>(body).unwrap_or_default();
        let errors = parsed["errors"].as_array().cloned().unwrap_or_default();
        let messages = errors
            .iter()
            .filter_map(|e| e["message"].as_str())
            .collect::<Vec<_>>()
            .join("; ");
        Self {
            step: "response",
            status: Some(status),
            codes: errors.iter().filter_map(|e| e["code"].as_i64()).collect(),
            reason: reason(if errors.is_empty() { body } else { &messages }, packet),
        }
    }
}
impl fmt::Display for RenderFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "step={}", self.step)?;
        if let Some(status) = self.status {
            write!(f, " status={status}")?;
        }
        if !self.codes.is_empty() {
            write!(f, " codes={:?}", self.codes)?;
        }
        if let Some(reason) = &self.reason {
            write!(f, " reason={reason:?}")?;
        }
        Ok(())
    }
}

fn reason(message: &str, packet: &Value) -> Option<String> {
    let message = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if message.is_empty() {
        return None;
    }
    let mut private = BTreeSet::new();
    collect(&packet["facts"], &mut private);
    if message.contains(['<', '\\'])
        || message.contains("data:")
        || words(&message).any(|word| private.contains(&word))
    {
        return Some(WITHHELD.into());
    }
    Some(message.chars().take(LIMIT).collect())
}
fn collect(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => out.extend(words(text)),
        Value::Number(number) => out.extend(words(&number.to_string())),
        Value::Array(rows) => rows.iter().for_each(|row| collect(row, out)),
        // The enrollment status is a fixed code such as "active".
        Value::Object(fields) => fields
            .iter()
            .filter(|(name, _)| *name != "status")
            .for_each(|(_, field)| collect(field, out)),
        Value::Null | Value::Bool(_) => (),
    }
}
/// Single characters are too common to identify anyone.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().nth(1).is_some())
        .map(str::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn packet() -> Value {
        json!({
            "document": {"templateKey": "enrollment-record.v1"},
            "facts": {
                "studentName": "Élève Test-Fictif",
                "schoolName": "École Démo",
                "status": "active",
                "names": ["Awa Sy"],
                "sessions": [{"displayLabel": "Physique"}],
                "amount": 42500
            }
        })
    }

    #[test]
    fn refusal_keeps_status_codes_and_message() {
        let body = r#"{"success":false,"errors":[{"code":2001,"message":"Rate limit exceeded"}]}"#;
        assert_eq!(
            RenderFailure::refused(429, body, &packet()).to_string(),
            r#"step=response status=429 codes=[2001] reason="Rate limit exceeded""#
        );
        assert_eq!(
            RenderFailure::refused(500, "", &packet()).to_string(),
            "step=response status=500"
        );
        assert_eq!(
            RenderFailure::refused(502, "bad\n gateway", &packet()).to_string(),
            r#"step=response status=502 reason="bad gateway""#
        );
    }

    #[test]
    fn thrown_message_is_bounded_to_one_line() {
        let message = format!("Too many active browsers\n{}", "x".repeat(500));
        let reason = RenderFailure::thrown("render", &message, &packet())
            .reason
            .unwrap();
        assert!(reason.starts_with("Too many active browsers x"));
        assert_eq!(reason.chars().count(), LIMIT);
    }

    #[test]
    fn document_content_is_withheld() {
        for message in [
            "Invalid input near ÉLÈVE",
            "Unexpected value fictif",
            "No glyph for Sy",
            "Cannot draw physique",
            "Bad amount 42500",
            "Could not parse <p>",
            r"Could not parse \u00c9l\u00e8ve",
            "Blocked data:image/png;base64,AAAA",
        ] {
            let failure = RenderFailure::thrown("render", message, &packet());
            assert_eq!(failure.reason.as_deref(), Some(WITHHELD), "{message}");
            let body = json!({"errors": [{"code": 7, "message": message}]}).to_string();
            let failure = RenderFailure::refused(422, &body, &packet());
            assert_eq!(failure.reason.as_deref(), Some(WITHHELD), "{message}");
            assert_eq!((failure.status, failure.codes), (Some(422), vec![7]));
        }
    }
}
