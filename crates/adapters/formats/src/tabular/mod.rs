//! Normalize tabular imports and package exports for the Worker.
mod csv;
mod limits;
mod table;
mod xlsx;

use crate::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

pub fn parse(xlsx: bool, bytes: &[u8]) -> Result<Value> {
    if bytes.is_empty() || bytes.len() > limits::FILE_BYTES {
        return Err("IMPORT_FILE_SIZE");
    }
    if xlsx {
        xlsx::read(bytes)
    } else {
        csv::read(bytes)
    }
}

pub fn serialize(input: &Value) -> Result<Value> {
    fn row(v: &Value) -> Result<&[Value]> {
        v.as_array().map(Vec::as_slice).ok_or("IMPORT_ROW_WIDTH")
    }
    let headers = row(&input["headers"])?;
    let data = input["rows"].as_array().ok_or("IMPORT_TABLE_EMPTY")?;
    let mut rows = Vec::with_capacity(data.len() + 1);
    rows.push(headers);
    for v in data {
        rows.push(row(v)?)
    }
    let bytes = match input["format"].as_str() {
        Some("csv") => csv::write(&rows),
        Some("xlsx") => xlsx::write(&rows)?,
        _ => return Err("IMPORT_FORMAT_UNSUPPORTED"),
    };
    let mut out = json!({"fileName":input["fileName"],"contentType":input["contentType"]});
    out["base64"] = Value::String(STANDARD.encode(bytes));
    if let Some(cursor) = input.get("nextCursor") {
        out["nextCursor"] = cursor.clone()
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_records() {
        let v = parse(false, b"name;phone\r\n\"A\nB\";\"+225\"\n\nAnn").unwrap();
        assert_eq!(
            v["rows"],
            json!([{"row":2,"cells":["A\nB","+225"]},{"row":5,"cells":["Ann",null]}])
        );
        assert_eq!(
            parse(false, b"a\n\"1\"trailing"),
            Err("IMPORT_CSV_QUOTE_INVALID")
        );
        assert_eq!(parse(false, b"a\n1;2"), Err("IMPORT_ROW_WIDTH"));
    }
    #[test]
    fn csv_formula_protection() {
        assert_eq!(
            String::from_utf8(csv::write(&[&[
                json!("=SUM(A1)"),
                json!("+225"),
                json!("-10")
            ]]))
            .unwrap(),
            "\u{feff}\"'=SUM(A1)\";\"+225\";\"-10\"\r\n"
        )
    }
    #[test]
    fn workbook_round_trip() {
        let input = json!({"headers":["code","text","amount","enabled"],"rows":[["0012","=2+2 & <A>",4,true]],"format":"xlsx"});
        let v = serialize(&input).unwrap();
        let bytes = STANDARD.decode(v["base64"].as_str().unwrap()).unwrap();
        let table = parse(true, &bytes).unwrap();
        assert_eq!(table["headers"], input["headers"]);
        assert_eq!(table["rows"][0]["cells"], input["rows"][0]);
        assert!(parse(true, b"not a workbook").is_err());
    }
}
