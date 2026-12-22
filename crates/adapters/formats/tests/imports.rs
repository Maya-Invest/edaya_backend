use base64::{Engine, engine::general_purpose::STANDARD};
use edaya_formats::{parse, serialize};
use serde_json::{Value, json};
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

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

fn part(bytes: &[u8], name: &str) -> String {
    let mut text = String::new();
    ZipArchive::new(Cursor::new(bytes))
        .unwrap()
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn workbook_uses_prompts_instead_of_example_records() {
    let headers = json!([
        "row_id",
        "on_existing",
        "identifier",
        "first_name",
        "class_name",
        "enrollment_effective_date",
        "is_repeating"
    ]);
    let data = download(
        json!({"fileName":"students-v2.xlsx","format":"xlsx","headers":headers,"rows":[]}),
    );
    let parsed = parse(true, &data).unwrap();
    assert_eq!(
        parsed,
        json!({"sheet":"Import","headers":headers,"rows":[]})
    );
    let xml = part(&data, "xl/worksheets/sheet1.xml");
    let sheet = roxmltree::Document::parse(&xml).unwrap();
    assert!(
        sheet
            .descendants()
            .any(|n| n.has_tag_name("pane") && n.attribute("state") == Some("frozen"))
    );
    let rules: Vec<_> = sheet
        .descendants()
        .filter(|n| n.has_tag_name("dataValidation"))
        .collect();
    assert_eq!(rules.len(), 7);
    assert!(
        rules
            .iter()
            .all(|n| n.attribute("showInputMessage") == Some("1")
                && n.attribute("showErrorMessage") == Some("0")
                && n.attribute("prompt").unwrap().encode_utf16().count() <= 255)
    );
    assert_eq!(rules[1].attribute("sqref"), Some("B2:B10001"));
    assert_eq!(
        rules[1].first_element_child().unwrap().text(),
        Some("\"S,M,O\"")
    );
    assert!(rules[4].attribute("prompt").unwrap().contains("6ème 1"));
    assert!(rules[5].attribute("prompt").unwrap().contains("2026-09-15"));
    assert_eq!(
        rules[6].first_element_child().unwrap().text(),
        Some("\"true,false\"")
    );
    assert!(sheet.descendants().all(|n| !n.has_tag_name("f")));
}

#[test]
fn correction_workbook_preserves_text_ids_and_filterable_rows() {
    let headers = json!([
        "row_id",
        "identifier",
        "_outcome",
        "_issues",
        "phone",
        "amount",
        "x<&\"_id"
    ]);
    let row = json!([
        "0001",
        "0021",
        "blocked",
        "IMPORT_AMOUNT_INVALID",
        "+2250102030405",
        1,
        "001"
    ]);
    let data = download(
        json!({"fileName":"corrections-example.xlsx","format":"xlsx","headers":headers,"rows":[row]}),
    );
    let parsed = parse(true, &data).unwrap();
    assert_eq!(parsed["headers"], headers);
    assert_eq!(parsed["rows"][0]["cells"], row);
    let styles = part(&data, "xl/styles.xml");
    let styles = roxmltree::Document::parse(&styles).unwrap();
    let formats: Vec<_> = styles
        .descendants()
        .filter(|n| n.has_tag_name("xf") && n.parent().unwrap().has_tag_name("cellXfs"))
        .collect();
    let xml = part(&data, "xl/worksheets/sheet1.xml");
    let sheet = roxmltree::Document::parse(&xml).unwrap();
    let cols: Vec<_> = sheet
        .descendants()
        .filter(|n| n.has_tag_name("col"))
        .collect();
    for i in [0, 1, 4, 6] {
        let style = cols[i]
            .attribute("style")
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert_eq!(formats[style].attribute("numFmtId"), Some("49"));
    }
    assert_eq!(cols[5].attribute("style"), Some("0"));
    assert!(
        sheet
            .descendants()
            .any(|n| n.has_tag_name("autoFilter") && n.attribute("ref") == Some("A1:G2"))
    );
    assert!(sheet.descendants().all(|n| !n.has_tag_name("formula1")));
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
