use super::{Document, Value, items, row, text};
use std::fmt::Write;

impl Document<'_> {
    pub(super) fn finance(&self, out: &mut String) {
        let f = &self.data["facts"];
        let v = &f["finance"];
        let currency = text(&v["currency"]);
        let money = |m: &Value| {
            let Some(n) = m.as_i64() else {
                return "—".into();
            };
            if matches!(currency.as_ref(), "XOF" | "XAF" | "JPY" | "KRW" | "VND") {
                format!("{n} {currency}")
            } else {
                format!("{:.2} {currency}", n as f64 / 100.)
            }
        };
        write!(
            out,
            "<p>{} · {}</p><table>",
            text(&v["at"]),
            text(&v["reference"])
        )
        .expect("writing to a string");
        row(
            out,
            &[
                self.label("Libellé", "Charge"),
                self.label("Échéance", "Due"),
                if v["payment"].is_number() {
                    self.label("Imputé", "Allocated")
                } else {
                    self.label("Reste", "Remaining")
                },
            ],
        );
        for line in items(&v["lines"]) {
            row(
                out,
                &[
                    &text(&line["label"]),
                    &text(&line["dueDay"]),
                    &money(&line["amount"]),
                ],
            )
        }
        out.push_str("</table>");
        if v["payment"].is_number() {
            write!(
                out,
                "<b>{} {}</b><p>{}</p>",
                self.label("Reçu", "Received"),
                money(&v["payment"]),
                self.label(
                    "Ce reçu ne garantit pas le règlement intégral des charges.",
                    "This receipt does not establish payment of all charges."
                )
            )
            .expect("writing to a string")
        }
        if v["available"].is_number() {
            write!(
                out,
                "<p>{} {}. {}</p>",
                self.label("Solde disponible", "Available balance"),
                money(&v["available"]),
                self.label(
                    "Un dépôt non imputé ne solde pas toutes les charges.",
                    "An unallocated deposit does not settle every charge."
                )
            )
            .expect("writing to a string")
        }
    }
}
