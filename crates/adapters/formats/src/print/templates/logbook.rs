use super::{Document, items, text};
use std::fmt::Write;

impl Document<'_> {
    pub(super) fn logbook(&self, out: &mut String) {
        let f = &self.data["facts"];
        for subject in items(&f["logbook"]["payload"]["subjects"]) {
            write!(
                out,
                "<h2>{} · {}</h2>",
                text(&subject["name"]),
                text(&subject["teacherName"])
            )
            .expect("writing to a string");
            for e in items(&subject["entries"]) {
                write!(
                    out,
                    "<strong>{} {} · {}</strong><p>{}</p><p>{}</p>",
                    text(&e["date"]),
                    text(&e["timeLabel"]),
                    text(&e["title"]),
                    text(&e["content"]),
                    text(&e["homework"])
                )
                .expect("writing to a string");
                for c in items(&e["chapters"]) {
                    write!(
                        out,
                        "<p>{} {} {}</p>",
                        text(&c["name"]),
                        text(&c["coverageLabel"]),
                        text(&c["notes"])
                    )
                    .expect("writing to a string")
                }
            }
        }
    }
}
