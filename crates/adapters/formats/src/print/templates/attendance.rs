use super::{Document, items, row, text};
use std::fmt::Write;

impl Document<'_> {
    pub(super) fn roster(&self, out: &mut String) {
        let attendance = self.key == "attendance-sheet.v1";
        out.push_str("<table>");
        let student = self.label("Élève", "Student");
        if attendance {
            row(
                out,
                &[
                    "#",
                    student,
                    self.label("Présent", "Present"),
                    self.label("Absent", "Absent"),
                ],
            );
        } else {
            row(out, &["#", student]);
        }

        // Keep the original ordering by escaped name. Equal names render identically.
        let mut names = items(&self.data["facts"]["names"])
            .iter()
            .map(text)
            .collect::<Vec<_>>();
        names.sort_unstable();
        let boxes = if attendance {
            "<td>☐</td><td>☐</td>"
        } else {
            ""
        };
        for (index, name) in names.into_iter().enumerate() {
            write!(out, "<tr><td>{}</td><td>{name}</td>{boxes}</tr>", index + 1)
                .expect("writing to a string");
        }
        out.push_str("</table>");
    }
}
