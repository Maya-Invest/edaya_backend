use super::{Document, Value, average, items, row, s, signers, text};
use std::fmt::Write;

fn sections(out: &mut String, data: &Value, list: &Value) {
    for section in items(list) {
        let teachers = &data["facts"]["report"]["teachers"][s(&section["classSubjectId"])];
        row(
            out,
            &[
                &text(&section["name"]),
                &text(&section["coefficient"]),
                &average(section),
                &text(&section["rank"]),
                &text(&section["comment"]),
                &signers(data, teachers),
            ],
        );
        sections(out, data, &section["subResults"]);
    }
}

impl Document<'_> {
    pub(super) fn transcript(&self, out: &mut String) {
        let f = &self.data["facts"];
        out.push_str("<table>");
        row(
            out,
            &[
                self.label("Période", "Period"),
                self.label("Moyenne", "Average"),
            ],
        );
        for v in items(&f["transcript"]) {
            row(out, &[&text(&v["period"]), &average(v)])
        }
        out.push_str("</table>")
    }
    pub(super) fn report_card(&self, out: &mut String) {
        let f = &self.data["facts"];
        let report = &f["report"];
        let result = &report["result"];
        write!(out, "<h2>{}</h2><table>", text(&report["periodLabel"]))
            .expect("writing to a string");
        row(
            out,
            &[
                self.label("Matière", "Subject"),
                "Coef.",
                self.label("Moyenne", "Average"),
                self.label("Rang", "Rank"),
                self.label("Appréciation", "Comment"),
                self.label("Enseignant", "Teacher"),
            ],
        );
        sections(out, self.data, &result["sectionResults"]);
        out.push_str("</table>");
        for p in items(&report["annual"]["periods"]) {
            write!(
                out,
                "<p>{} · {}</p>",
                text(&p["period"]["name"]),
                average(&p["result"])
            )
            .expect("writing to a string")
        }
        write!(
            out,
            "<h2>{} {} · {} {} / {}</h2><p>{} {}</p><p>{}</p><p>{}</p><p>{}</p>",
            self.label("Moyenne", "Average"),
            average(result),
            self.label("Rang", "Rank"),
            text(&result["rank"]),
            text(&result["classSize"]),
            self.label("Absences", "Absences"),
            text(&result["attendanceSummary"]["absenceCount"]),
            text(&result["teacherComment"]),
            text(&result["principalComment"]),
            signers(self.data, &report["homeroom"])
        )
        .expect("writing to a string");
    }
}
