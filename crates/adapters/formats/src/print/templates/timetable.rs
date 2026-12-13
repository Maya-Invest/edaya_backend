use super::{Document, items, row, text};

impl Document<'_> {
    pub(super) fn timetable(&self, out: &mut String) {
        let f = &self.data["facts"];
        out.push_str("<table>");
        row(
            out,
            &[
                self.label("Début", "Start"),
                self.label("Classe", "Class"),
                self.label("Séance", "Session"),
            ],
        );
        for v in items(&f["sessions"]) {
            row(
                out,
                &[
                    &text(&v["startsAt"]),
                    &text(&v["classLabel"]),
                    &text(&v["displayLabel"]),
                ],
            )
        }
        out.push_str("</table>");
    }
}
