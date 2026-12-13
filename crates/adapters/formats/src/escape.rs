//! Escape text included in HTML and spreadsheet XML.
use std::borrow::Cow;

/// Borrow ordinary text. Copy UTF-8 runs only when a reserved ASCII byte occurs.
pub(crate) fn escaped(s: &str) -> Cow<'_, str> {
    // Large inline image URIs normally contain no reserved bytes. Slice
    // searches avoid a branch per byte on this common path.
    if s.len() >= 256 && !b"&<>\"'".iter().any(|b| s.as_bytes().contains(b)) {
        return Cow::Borrowed(s);
    }
    let mut out = String::new();
    let mut start = 0;
    for (i, byte) in s.bytes().enumerate() {
        let entity = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            _ => continue,
        };
        if start == 0 {
            out.reserve(s.len() + entity.len() - 1);
        }
        out.push_str(&s[start..i]);
        out.push_str(entity);
        start = i + 1;
    }
    if start == 0 {
        return Cow::Borrowed(s);
    }
    out.push_str(&s[start..]);
    Cow::Owned(out)
}

pub fn escape(s: &str) -> String {
    escaped(s).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrows_plain_text_and_escapes_each_character_once() {
        assert!(matches!(escaped("École 漢字"), Cow::Borrowed(_)));
        assert_eq!(
            escape("<École & \"A\">'&amp;"),
            "&lt;École &amp; &quot;A&quot;&gt;&#39;&amp;amp;"
        );
    }
}
