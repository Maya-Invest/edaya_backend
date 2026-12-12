//! Print the immutable, school-authorized document facts. No external URLs.
use super::escape;
use serde_json::Value;
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn text(v: &Value) -> String {
    match v {
        Value::Number(n) => n.to_string(),
        Value::String(t) => escape(t),
        _ => String::new(),
    }
}
fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn image(v: &Value) -> String {
    if ["png", "jpeg", "webp"]
        .iter()
        .any(|ty| s(v).starts_with(&format!("data:image/{ty};base64,")))
    {
        format!("<img alt=\"\" src=\"{}\">", text(v))
    } else {
        String::new()
    }
}
fn row(out: &mut String, cells: &[String]) {
    out.push_str("<tr>");
    for cell in cells {
        out.push_str(&format!("<td>{cell}</td>"))
    }
    out.push_str("</tr>");
}
fn average(v: &Value) -> String {
    let g = &v["grading"];
    let Some(score) = g["value"]
        .as_f64()
        .or(v["average"].as_f64())
        .or(v["overallAverage"].as_f64())
    else {
        return "—".into();
    };
    let places = g["decimalPlaces"].as_u64().unwrap_or(2).min(6) as usize;
    format!(
        "{score:.places$} / {} {}",
        g["maximum"].as_f64().unwrap_or(20.),
        text(&g["mention"]["code"])
    )
}
fn signers(data: &Value, people: &Value) -> String {
    items(people)
        .iter()
        .map(|p| {
            format!(
                "{} {}",
                text(&p["name"]),
                image(&data["assets"][format!("teacher:{}", s(&p["teacherId"]))])
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
fn sections(out: &mut String, data: &Value, list: &Value) {
    for section in items(list) {
        let teachers = &data["facts"]["report"]["teachers"][s(&section["classSubjectId"])];
        row(
            out,
            &[
                text(&section["name"]),
                text(&section["coefficient"]),
                average(section),
                text(&section["rank"]),
                text(&section["comment"]),
                signers(data, teachers),
            ],
        );
        sections(out, data, &section["subResults"]);
    }
}
pub fn html(data: &Value) -> Option<String> {
    let d = &data["document"];
    let f = &data["facts"];
    let a = &data["assets"];
    let en = d["locale"] == "en";
    let pick = |fr: &str, en_text: &str| {
        if en {
            en_text.to_string()
        } else {
            fr.to_string()
        }
    };
    let key = s(&d["templateKey"]);
    let mut out = String::from(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"><style>
body{font:12px/1.45 Arial,sans-serif;color:#183143;margin:0}header,footer{display:flex;align-items:center;justify-content:space-between;gap:16px}header{border-bottom:2px solid #12685c;padding-bottom:14px}h1{margin:24px 0 12px;color:#115d52;font-size:22px}h2{font-size:15px;break-after:avoid}p{white-space:pre-line}img{max-width:104px;max-height:85px;object-fit:contain}table{border-collapse:collapse;width:100%;margin:14px 0 24px}td{border-bottom:1px solid #cedddd;padding:6px;overflow-wrap:anywhere}tr{break-inside:avoid}tr:first-child{background:#e5f1ef;font-weight:bold}footer{margin-top:24px;border-top:1px solid #cad8d6;padding-top:12px}small{color:#395568}td img{max-width:65px;max-height:36px}</style></head><body>"#,
    );
    out.push_str(&format!("<header>{}<div><b>{}</b><br>{} {}<br>{}</div><div>{}<br>{}</div></header><h1>{}</h1><small>{} {}</small>",
        image(&a["logoUrl"]),text(&f["schoolName"]),text(&f["schoolAddress"]),text(&f["schoolCity"]),text(&f["schoolPhone"]),text(&f["schoolYear"]),text(&f["schoolCode"]),text(&d["title"]),text(&d["number"]),text(&d["createdAt"])));
    out.push_str(&format!(
        "<h2>{} {} {}</h2><p>{} {}</p>",
        text(&f["studentName"]),
        text(&f["matricule"]),
        text(&f["classLabel"]),
        text(&f["teacherName"]),
        text(&f["date"])
    ));
    if matches!(
        key,
        "student-id-card.v1" | "report-card.v1" | "annual-report-card.v1" | "enrollment-record.v1"
    ) {
        out.push_str(&format!(
            "{} <p>{} {}</p>",
            image(&a["photoUrl"]),
            pick("Né(e) le", "Born on"),
            text(&f["birthDate"])
        ))
    }
    match key {
        "class-roster.v1" | "attendance-sheet.v1" => {
            let attendance = key == "attendance-sheet.v1";
            out.push_str("<table>");
            let mut head = vec!["#".into(), pick("Élève", "Student")];
            if attendance {
                head.extend([pick("Présent", "Present"), pick("Absent", "Absent")])
            }
            row(&mut out, &head);
            let mut names = items(&f["names"]).iter().map(text).collect::<Vec<_>>();
            names.sort();
            for (index, name) in names.into_iter().enumerate() {
                let mut values = vec![(index + 1).to_string(), name];
                if attendance {
                    values.extend(["☐".into(), "☐".into()])
                }
                row(&mut out, &values)
            }
            out.push_str("</table>");
        }
        "class-timetable.v1" | "teacher-timetable.v1" => {
            out.push_str("<table>");
            row(
                &mut out,
                &[
                    pick("Début", "Start"),
                    pick("Classe", "Class"),
                    pick("Séance", "Session"),
                ],
            );
            for v in items(&f["sessions"]) {
                row(
                    &mut out,
                    &[
                        text(&v["startsAt"]),
                        text(&v["classLabel"]),
                        text(&v["displayLabel"]),
                    ],
                )
            }
            out.push_str("</table>");
        }
        "annual-transcript.v1" => {
            out.push_str("<table>");
            row(
                &mut out,
                &[pick("Période", "Period"), pick("Moyenne", "Average")],
            );
            for v in items(&f["transcript"]) {
                row(&mut out, &[text(&v["period"]), average(v)])
            }
            out.push_str("</table>")
        }
        "report-card.v1" | "annual-report-card.v1" => {
            let report = &f["report"];
            let result = &report["result"];
            out.push_str(&format!("<h2>{}</h2><table>", text(&report["periodLabel"])));
            row(
                &mut out,
                &[
                    pick("Matière", "Subject"),
                    "Coef.".into(),
                    pick("Moyenne", "Average"),
                    pick("Rang", "Rank"),
                    pick("Appréciation", "Comment"),
                    pick("Enseignant", "Teacher"),
                ],
            );
            sections(&mut out, data, &result["sectionResults"]);
            out.push_str("</table>");
            for p in items(&report["annual"]["periods"]) {
                out.push_str(&format!(
                    "<p>{} · {}</p>",
                    text(&p["period"]["name"]),
                    average(&p["result"])
                ))
            }
            out.push_str(&format!(
                "<h2>{} {} · {} {} / {}</h2><p>{} {}</p><p>{}</p><p>{}</p><p>{}</p>",
                pick("Moyenne", "Average"),
                average(result),
                pick("Rang", "Rank"),
                text(&result["rank"]),
                text(&result["classSize"]),
                pick("Absences", "Absences"),
                text(&result["attendanceSummary"]["absenceCount"]),
                text(&result["teacherComment"]),
                text(&result["principalComment"]),
                signers(data, &report["homeroom"])
            ));
        }
        "logbook.v1" => {
            for subject in items(&f["logbook"]["payload"]["subjects"]) {
                out.push_str(&format!(
                    "<h2>{} · {}</h2>",
                    text(&subject["name"]),
                    text(&subject["teacherName"])
                ));
                for e in items(&subject["entries"]) {
                    out.push_str(&format!(
                        "<strong>{} {} · {}</strong><p>{}</p><p>{}</p>",
                        text(&e["date"]),
                        text(&e["timeLabel"]),
                        text(&e["title"]),
                        text(&e["content"]),
                        text(&e["homework"])
                    ));
                    for c in items(&e["chapters"]) {
                        out.push_str(&format!(
                            "<p>{} {} {}</p>",
                            text(&c["name"]),
                            text(&c["coverageLabel"]),
                            text(&c["notes"])
                        ))
                    }
                }
            }
        }
        "invoice.v1"
        | "account-statement.v1"
        | "payment-reminder.v1"
        | "receipt.v1"
        | "settlement-quittance.v1" => {
            let v = &f["finance"];
            let currency = text(&v["currency"]);
            let money = |m: &Value| {
                let Some(n) = m.as_i64() else {
                    return "—".into();
                };
                if matches!(currency.as_str(), "XOF" | "XAF" | "JPY" | "KRW" | "VND") {
                    format!("{n} {currency}")
                } else {
                    format!("{:.2} {currency}", n as f64 / 100.)
                }
            };
            out.push_str(&format!(
                "<p>{} · {}</p><table>",
                text(&v["at"]),
                text(&v["reference"])
            ));
            row(
                &mut out,
                &[
                    pick("Libellé", "Charge"),
                    pick("Échéance", "Due"),
                    if v["payment"].is_number() {
                        pick("Imputé", "Allocated")
                    } else {
                        pick("Reste", "Remaining")
                    },
                ],
            );
            for line in items(&v["lines"]) {
                row(
                    &mut out,
                    &[
                        text(&line["label"]),
                        text(&line["dueDay"]),
                        money(&line["amount"]),
                    ],
                )
            }
            out.push_str("</table>");
            if v["payment"].is_number() {
                out.push_str(&format!(
                    "<b>{} {}</b><p>{}</p>",
                    pick("Reçu", "Received"),
                    money(&v["payment"]),
                    pick(
                        "Ce reçu ne garantit pas le règlement intégral des charges.",
                        "This receipt does not establish payment of all charges."
                    )
                ))
            }
            if v["available"].is_number() {
                out.push_str(&format!(
                    "<p>{} {}. {}</p>",
                    pick("Solde disponible", "Available balance"),
                    money(&v["available"]),
                    pick(
                        "Un dépôt non imputé ne solde pas toutes les charges.",
                        "An unallocated deposit does not settle every charge."
                    )
                ))
            }
        }
        "convocation.v1" => {
            for k in ["recipient", "date", "location", "reason"] {
                out.push_str(&format!("<p>{}</p>", text(&f["staffFields"][k])))
            }
        }
        "incident-report.v1" => {
            out.push_str(&format!("<p>{}</p>", text(&f["incident"]["at"])));
            for v in items(&f["names"])
                .iter()
                .chain(items(&f["incident"]["paragraphs"]))
            {
                out.push_str(&format!("<p>{}</p>", text(v)))
            }
            out.push_str(&signers(data, &f["incident"]["reporters"]));
        }
        "student-id-card.v1" => (),
        "withdrawal-certificate.v1" | "schooling-certificate.v1" | "enrollment-record.v1" => {
            let (action, date) = if key == "withdrawal-certificate.v1" {
                (pick("a été radié(e) de", "was withdrawn from"), "endedAt")
            } else {
                (pick("est scolarisé(e) à", "is enrolled at"), "schoolYear")
            };
            out.push_str(&format!(
                "<p>{} {action} {} · {}.</p><p>{} {}</p>",
                text(&f["studentName"]),
                text(&f["schoolName"]),
                text(&f[date]),
                text(&f["status"]),
                text(&f["endReason"])
            ));
        }
        _ => return None,
    }
    out.push_str(&format!(
        "<footer>{} {} {}</footer></body></html>",
        image(&a["stampUrl"]),
        text(&d["number"]),
        image(&a["signatureUrl"])
    ));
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
