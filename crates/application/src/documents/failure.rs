//! Explain a renderer failure to operators. Clients only see the stored code.
use serde_json::Value;
use std::fmt;

const UNRECOGNIZED: &str = "unrecognized";
/// Messages from the browser service and the RPC layer, most specific first.
/// Match in lowercase and log only the text given here.
const KNOWN: [(&str, &str); 9] = [
    (
        "browser time limit exceeded",
        "Browser time limit exceeded for today",
    ),
    ("rate limit exceeded", "Rate limit exceeded"),
    ("too many requests", "Too many requests"),
    (
        "unable to create new browser",
        "Unable to create new browser",
    ),
    ("request entity too large", "Request entity too large"),
    ("unprocessable entity", "Unprocessable entity"),
    ("timed out", "Timeout"),
    ("timeout", "Timeout"),
    (
        "does not implement the method",
        "Remote method not implemented",
    ),
];
/// The service can raise the same engine errors for faults of its own. They
/// describe this Worker's binding only when the call itself throws.
const BINDING: [(&str, &str); 2] = [
    ("is not a function", "Browser method missing"),
    (
        "cannot read properties of undefined",
        "Browser binding missing",
    ),
];

/// The step that failed and a recognized explanation from the browser service.
/// The service can echo names, amounts or images from the document. `reason`
/// is static so that its own text can never be kept.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RenderFailure {
    step: &'static str,
    status: Option<u16>,
    codes: Vec<u32>,
    reason: Option<&'static str>,
}
impl RenderFailure {
    pub fn at(step: &'static str) -> Self {
        Self {
            step,
            ..Self::default()
        }
    }
    pub fn thrown(step: &'static str, message: &str) -> Self {
        Self {
            reason: recognize(step, message),
            ..Self::at(step)
        }
    }
    pub fn refused(status: u16, body: &str) -> Self {
        const STEP: &str = "response";
        let Ok(parsed) = serde_json::from_str::<Value>(body) else {
            return Self {
                status: Some(status),
                ..Self::thrown(STEP, body)
            };
        };
        let errors = parsed["errors"].as_array().map_or(&[][..], Vec::as_slice);
        // The rest of a structured body can repeat request options.
        let message = errors
            .iter()
            .filter_map(|error| error["message"].as_str())
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            step: STEP,
            status: Some(status),
            codes: errors
                .iter()
                .filter_map(|error| error["code"].as_u64()?.try_into().ok())
                // Service codes are short. A longer number could be a contact.
                .filter(|code| *code < 100_000)
                .take(5)
                .collect(),
            reason: recognize(STEP, &message).or(Some(UNRECOGNIZED)),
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
        if let Some(reason) = self.reason {
            write!(f, " reason={reason:?}")?;
        }
        Ok(())
    }
}

fn recognize(step: &str, message: &str) -> Option<&'static str> {
    let message = message.trim().to_lowercase();
    if message.is_empty() {
        return None;
    }
    let binding = if step == "call" { &BINDING[..] } else { &[] };
    let known = binding
        .iter()
        .chain(&KNOWN)
        .find(|(text, _)| message.contains(text));
    Some(known.map_or(UNRECOGNIZED, |(_, reason)| reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refusal_keeps_status_codes_and_known_reason() {
        for (status, body, expected) in [
            (
                429,
                r#"{"success":false,"errors":[{"code":2001,"message":"Rate limit exceeded"}]}"#,
                r#"step=response status=429 codes=[2001] reason="Rate limit exceeded""#,
            ),
            (500, "", "step=response status=500"),
            (
                502,
                "<html>bad gateway</html>",
                r#"step=response status=502 reason="unrecognized""#,
            ),
        ] {
            assert_eq!(RenderFailure::refused(status, body).to_string(), expected);
        }
    }

    #[test]
    fn thrown_error_uses_the_most_specific_known_reason() {
        for (message, expected) in [
            (
                "Error processing the request: Unable to create new browser: code: 429: message: Browser time limit exceeded for today",
                "Browser time limit exceeded for today",
            ),
            (
                "Unable to create new browser",
                "Unable to create new browser",
            ),
            ("Navigation TIMEOUT of 30000 ms exceeded", "Timeout"),
            (
                "The RPC receiver does not implement the method \"call\".",
                "Remote method not implemented",
            ),
        ] {
            assert_eq!(
                RenderFailure::thrown("render", message).to_string(),
                format!("step=render reason={expected:?}")
            );
        }
        assert_eq!(
            RenderFailure::thrown("render", " ").to_string(),
            "step=render"
        );
    }

    #[test]
    fn engine_errors_describe_the_binding_only_when_the_call_throws() {
        for (message, expected) in [
            ("t.quickAction is not a function", "Browser method missing"),
            (
                "Cannot read properties of undefined (reading 'quickAction')",
                "Browser binding missing",
            ),
        ] {
            assert_eq!(
                RenderFailure::thrown("call", message).to_string(),
                format!("step=call reason={expected:?}")
            );
            assert_eq!(
                RenderFailure::thrown("render", message).to_string(),
                r#"step=render reason="unrecognized""#
            );
        }
        assert_eq!(
            RenderFailure::thrown("call", "Rate limit exceeded").to_string(),
            r#"step=call reason="Rate limit exceeded""#
        );
    }

    #[test]
    fn structured_refusal_ignores_text_outside_error_messages() {
        for errors in [
            json!([{"code": 2002, "message": "Bad CSS"}]),
            json!([{"code": 2002}]),
            json!(null),
        ] {
            let body = json!({"errors": errors, "request": {"timeout": 30000}}).to_string();
            let failure = RenderFailure::refused(400, &body);
            assert_eq!(failure.reason, Some(UNRECOGNIZED), "{body}");
        }
        let body = json!({"errors": [{"message": "Other"}, {"message": "Navigation timeout"}]});
        assert_eq!(
            RenderFailure::refused(422, &body.to_string()).reason,
            Some("Timeout")
        );
    }

    #[test]
    fn document_content_is_never_kept() {
        for private in [
            "Élève Test-Fictif",
            r#"..."phyrine Fict"... is not valid JSON"#,
            "Invalid text: Zéphyr...",
            "Bad amount 42.50",
            "Bad number PAY-000123",
            "Unreadable image chunk ANSUhEUg",
            "Blocked data:image/png;base64,iVBORw0KGgo",
            "Could not parse <p>",
            r"Could not parse \u00c9l\u00e8ve",
            "李",
        ] {
            let failure = RenderFailure::thrown("render", private);
            assert_eq!(failure.to_string(), r#"step=render reason="unrecognized""#);
            let body = json!({"errors": [{"code": 7, "message": private}]}).to_string();
            assert_eq!(
                RenderFailure::refused(422, &body).to_string(),
                r#"step=response status=422 codes=[7] reason="unrecognized""#
            );
            // A known message can carry private content on either side.
            let mixed = format!("{private}: Rate limit exceeded for {private}");
            assert_eq!(
                RenderFailure::thrown("render", &mixed).to_string(),
                r#"step=render reason="Rate limit exceeded""#
            );
        }
    }

    #[test]
    fn unusual_codes_are_dropped() {
        let body = json!({"errors": [
            {"code": 224_620_000_000_u64}, {"code": 100_000}, {"code": -1},
            {"code": 42.5}, {"code": "Zéphyrine"}, {}, "Zéphyrine", {"code": 99_999}
        ]});
        assert_eq!(
            RenderFailure::refused(400, &body.to_string()).codes,
            [99_999]
        );
        let body = json!({"errors": vec![json!({"code": 1}); 50]});
        assert_eq!(
            RenderFailure::refused(400, &body.to_string()).codes.len(),
            5
        );
    }
}
