use super::{Document, items, signers, text};
use std::fmt::Write;

impl Document<'_> {
    pub(super) fn convocation(&self, out: &mut String) {
        let f = &self.data["facts"];
        for k in ["recipient", "date", "location", "reason"] {
            write!(out, "<p>{}</p>", text(&f["staffFields"][k])).expect("writing to a string")
        }
    }
    pub(super) fn incident(&self, out: &mut String) {
        let f = &self.data["facts"];
        write!(out, "<p>{}</p>", text(&f["incident"]["at"])).expect("writing to a string");
        for v in items(&f["names"])
            .iter()
            .chain(items(&f["incident"]["paragraphs"]))
        {
            write!(out, "<p>{}</p>", text(v)).expect("writing to a string")
        }
        out.push_str(&signers(self.data, &f["incident"]["reporters"]));
    }
}
