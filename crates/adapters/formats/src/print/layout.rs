use super::{Document, image, text};
use std::fmt::Write;

pub(super) fn row(out: &mut String, cells: &[&str]) {
    out.push_str("<tr>");
    for cell in cells {
        out.push_str("<td>");
        out.push_str(cell);
        out.push_str("</td>");
    }
    out.push_str("</tr>");
}

impl Document<'_> {
    pub(super) fn header(&self) -> String {
        let data = self.data;
        let key = self.key;
        let d = &data["document"];
        let f = &data["facts"];
        let a = &data["assets"];
        let mut out = String::from(
            r#"<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"><style>
body{font:12px/1.45 Arial,sans-serif;color:#183143;margin:0}header,footer{display:flex;align-items:center;justify-content:space-between;gap:16px}header{border-bottom:2px solid #12685c;padding-bottom:14px}h1{margin:24px 0 12px;color:#115d52;font-size:22px}h2{font-size:15px;break-after:avoid}p{white-space:pre-line}img{max-width:104px;max-height:85px;object-fit:contain}table{border-collapse:collapse;width:100%;margin:14px 0 24px}td{border-bottom:1px solid #cedddd;padding:6px;overflow-wrap:anywhere}tr{break-inside:avoid}tr:first-child{background:#e5f1ef;font-weight:bold}footer{margin-top:24px;border-top:1px solid #cad8d6;padding-top:12px}small{color:#395568}td img{max-width:65px;max-height:36px}</style></head><body>"#,
        );
        out.push_str("<header>");
        image(&mut out, &a["logoUrl"]);
        write!(out,
            "<div><b>{}</b><br>{} {}<br>{}</div><div>{}<br>{}</div></header><h1>{}</h1><small>{} {}</small>",
            text(&f["schoolName"]), text(&f["schoolAddress"]), text(&f["schoolCity"]),
            text(&f["schoolPhone"]), text(&f["schoolYear"]), text(&f["schoolCode"]),
            text(&d["title"]), text(&d["number"]), text(&d["createdAt"])
        ).expect("writing to a string");
        write!(
            out,
            "<h2>{} {} {}</h2><p>{} {}</p>",
            text(&f["studentName"]),
            text(&f["matricule"]),
            text(&f["classLabel"]),
            text(&f["teacherName"]),
            text(&f["date"])
        )
        .expect("writing to a string");
        if matches!(
            key,
            "student-id-card.v1"
                | "report-card.v1"
                | "annual-report-card.v1"
                | "enrollment-record.v1"
        ) {
            image(&mut out, &a["photoUrl"]);
            write!(
                out,
                " <p>{} {}</p>",
                self.label("Né(e) le", "Born on"),
                text(&f["birthDate"])
            )
            .expect("writing to a string");
        }
        out
    }

    pub(super) fn footer(&self, out: &mut String) {
        let d = &self.data["document"];
        let a = &self.data["assets"];
        out.push_str("<footer>");
        image(out, &a["stampUrl"]);
        out.push(' ');
        out.push_str(&text(&d["number"]));
        out.push(' ');
        image(out, &a["signatureUrl"]);
        out.push_str("</footer></body></html>");
    }
}
