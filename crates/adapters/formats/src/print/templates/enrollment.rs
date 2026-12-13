use super::{Document, text};
use std::fmt::Write;

impl Document<'_> {
    pub(super) fn enrollment(&self, out: &mut String) {
        let f = &self.data["facts"];
        let (action, date) = if self.key == "withdrawal-certificate.v1" {
            (
                self.label("a été radié(e) de", "was withdrawn from"),
                "endedAt",
            )
        } else {
            (
                self.label("est scolarisé(e) à", "is enrolled at"),
                "schoolYear",
            )
        };
        write!(
            out,
            "<p>{} {action} {} · {}.</p><p>{} {}</p>",
            text(&f["studentName"]),
            text(&f["schoolName"]),
            text(&f[date]),
            text(&f["status"]),
            text(&f["endReason"])
        )
        .expect("writing to a string");
    }
}
