use super::{BAD, LIMIT, TYPE};
use crate::{Result, tabular::limits::COLUMNS};
use roxmltree::Node;
use serde_json::{Value, json};

pub(super) fn texts(n: Node) -> String {
    n.descendants()
        .filter(|v| v.has_tag_name("t"))
        .filter_map(|v| v.text())
        .collect()
}

pub(super) fn col(reference: &str) -> Result<usize> {
    let mut i = 0;
    for b in reference.bytes().take_while(u8::is_ascii_uppercase) {
        i = i * 26 + usize::from(b - b'A' + 1);
        if i > COLUMNS {
            return Err(LIMIT);
        }
    }
    i.checked_sub(1).ok_or(BAD)
}

pub(super) fn value(c: Node, strings: &[String], styles: &[String], epoch: bool) -> Result<Value> {
    if c.children().any(|v| v.has_tag_name("f")) {
        return Err(TYPE);
    }
    if c.attribute("t") == Some("inlineStr") {
        return Ok(Value::String(texts(c)));
    }
    let Some(s) = c
        .children()
        .find(|v| v.has_tag_name("v"))
        .and_then(|v| v.text())
    else {
        return Ok(Value::Null);
    };
    match c.attribute("t").unwrap_or("n") {
        "s" => Ok(Value::String(
            strings
                .get(s.parse::<usize>().map_err(|_| BAD)?)
                .ok_or(BAD)?
                .clone(),
        )),
        "str" => Ok(json!(s)),
        "d" => Ok(json!(s.split('T').next())),
        "b" => Ok(json!(s == "1" || s == "true")),
        "n" => {
            let n = s.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(BAD)?;
            let style = c
                .attribute("s")
                .and_then(|x| x.parse::<usize>().ok())
                .and_then(|i| styles.get(i))
                .map(String::as_str)
                .unwrap_or("");
            if !style.is_empty() && style.bytes().all(|b| b == b'0') {
                if style.len() > 255 {
                    return Err(LIMIT);
                }
                return Ok(Value::String(format!(
                    "{:0>width$}",
                    n.to_string(),
                    width = style.len()
                )));
            }
            if style == "date" || style.contains(['y', 'Y', 'd', 'D']) && !style.contains('"') {
                let base = if epoch { (1904, 1, 1) } else { (1899, 12, 30) };
                let date = chrono::NaiveDate::from_ymd_opt(base.0, base.1, base.2)
                    .and_then(|base| base.checked_add_days(chrono::Days::new(n.floor() as u64)))
                    .ok_or(BAD)?;
                return Ok(Value::String(date.to_string()));
            }
            if n.fract() == 0. && n.abs() < 9e15 {
                Ok(json!(n as i64))
            } else {
                Ok(json!(n))
            }
        }
        _ => Err(TYPE),
    }
}
