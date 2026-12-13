//! Print the immutable, school-authorized document facts. No external URLs.
mod formatting;
mod layout;
mod templates;

use formatting::{average, image, items, s, signers, text};
use layout::row;
use serde_json::Value;

/// The template reads only the authorized facts and embedded assets.
struct Document<'a> {
    data: &'a Value,
    key: &'a str,
    english: bool,
}

impl Document<'_> {
    fn label(&self, fr: &'static str, en: &'static str) -> &'static str {
        if self.english { en } else { fr }
    }
}

pub fn html(data: &Value) -> Option<String> {
    let document = Document {
        data,
        key: s(&data["document"]["templateKey"]),
        english: data["document"]["locale"] == "en",
    };
    let mut out = document.header();
    document.render(&mut out)?;
    document.footer(&mut out);
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn untrusted_fields() {
        let result=super::html(&serde_json::json!({"document":{"templateKey":"class-roster.v1","title":"<script>"},"assets":{"logoUrl":"https://tracker.example"},"facts":{"names":["<&"],"subjectId":"private"}})).unwrap();
        assert!(
            result.contains("&lt;&amp;")
                && !result.contains("<script>")
                && !result.contains("tracker")
                && !result.contains("private")
        );
    }
}
