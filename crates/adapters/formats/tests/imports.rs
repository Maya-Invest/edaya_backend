use base64::{Engine, engine::general_purpose::STANDARD};
use edaya_formats::{parse, serialize};
use serde_json::{Value, json};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn download(input: Value) -> Vec<u8> {
    let output = serialize(&input).unwrap();
    assert_eq!(output.get("nextCursor"), input.get("nextCursor"));
    assert_eq!(output["fileName"], input["fileName"]);
    STANDARD.decode(output["base64"].as_str().unwrap()).unwrap()
}

#[test]
fn csv_preserves_multiline_locations_quotes_and_partial_rows() {
    let text = "\u{feff}name,\u{22}city;code\u{22},note\r\n\"A \"\"B\"\"\",\"Abidjan\",\"é\r\né\"\r\n,,\rOnly";
    let data = parse(false, text.as_bytes()).unwrap();
    assert_eq!(
        data,
        json!({"headers":["name","city;code","note"],"rows":[
            {"row":2,"cells":["A \"B\"","Abidjan","é\r\né"]},
            {"row":5,"cells":["Only",null,null]}
        ]})
    );
    assert_eq!(
        parse(false, b"x\tz\n\"x\"\ty\n").unwrap()["rows"][0]["cells"],
        json!(["x", "y"])
    );
    for bad in ["x\n\"unterminated", "x\n\"a\"b", "x\na\"b"] {
        assert_eq!(
            parse(false, bad.as_bytes()),
            Err("IMPORT_CSV_QUOTE_INVALID")
        );
    }
    assert_eq!(parse(false, &[0xff, 0xfe]), Err("IMPORT_CSV_UTF8_REQUIRED"));
}

#[test]
fn csv_limits_count_utf16_units_and_nonempty_records() {
    let full = "😀".repeat(16_384);
    assert_eq!(
        parse(false, format!("x\n{full}").as_bytes()).unwrap()["rows"][0]["cells"][0],
        full
    );
    assert_eq!(
        parse(false, format!("x\n{full}a").as_bytes()),
        Err("IMPORT_CELL_LIMIT")
    );
    let rows = format!("header\n\n{}", "x\n".repeat(10_000));
    assert_eq!(
        parse(false, rows.as_bytes()).unwrap()["rows"][9999]["row"],
        10002
    );
    assert_eq!(
        parse(false, format!("{rows}a").as_bytes()),
        Err("IMPORT_ROW_LIMIT")
    );
    assert_eq!(
        parse(false, ";".repeat(128).as_bytes()),
        Err("IMPORT_COLUMN_LIMIT")
    );
}

#[test]
fn csv_download_escapes_formulas_and_keeps_phone_numbers() {
    let data = download(
        json!({"fileName":"contacts.csv","format":"csv","nextCursor":"p",
        "headers":["text","phone","number","formula","bool"],
        "rows":[["A \"quote\"","+225 12-34",-5,"@cmd",true],["=A1","+SUM(2)","-cmd","\tcell",null]]}),
    );
    let parsed = parse(false, &data).unwrap();
    assert_eq!(
        parsed["rows"][0]["cells"],
        json!(["A \"quote\"", "+225 12-34", "-5", "'@cmd", "true"])
    );
    assert_eq!(
        parsed["rows"][1]["cells"],
        json!(["'=A1", "'+SUM(2)", "'-cmd", "'\tcell", ""])
    );
}

#[test]
fn xlsx_round_trip_handles_sparse_columns_past_z_and_inline_text() {
    let headers: Vec<_> = (0..28).map(|i| format!("field-{i}")).collect();
    let mut row = vec![Value::Null; 28];
    row[0] = json!("0012");
    row[1] = json!(" =1 + 2 & <é> ' \" ");
    row[3] = json!(-1.25);
    row[26] = json!(true);
    row[27] = json!(4);
    let data = download(
        json!({"fileName":"class.xlsx","format":"xlsx","nextCursor":null,
        "headers":headers,"rows":[row,["short"]]}),
    );
    let table = parse(true, &data).unwrap();
    assert_eq!(table["headers"], json!(headers));
    assert_eq!(table["rows"][0]["cells"], json!(row));
    assert_eq!(table["rows"][1]["cells"].as_array().unwrap().len(), 28);
    assert_eq!(table["sheet"], "Import");
}

fn workbook(sheet: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    for (path, xml) in [
        (
            "xl/workbook.xml",
            r#"<workbook><sheet name="Main" id="s"/></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships><Relationship Id="s" Target="sheet.xml"/></Relationships>"#,
        ),
        ("xl/sheet.xml", sheet),
    ] {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn xlsx_rejects_formulas_links_and_unbounded_coordinates() {
    for xml in [
        "<data><row><c><f>A1</f></c></row></data>",
        "<data><hyperlink/></data>",
    ] {
        assert_eq!(
            parse(true, &workbook(xml)),
            Err("IMPORT_CELL_TYPE_UNSUPPORTED")
        );
    }
    for xml in [
        r#"<data><row r="10002"/></data>"#,
        r#"<data><row><c r="ZZ1"/></row></data>"#,
    ] {
        assert_eq!(parse(true, &workbook(xml)), Err("IMPORT_WORKBOOK_LIMIT"));
    }
}
