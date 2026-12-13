use super::{BAD, LIMIT, MAX, TYPE};
use crate::{Result, escape::escaped};
use serde_json::Value;
use std::{
    fmt::Write,
    io::{Cursor, Write as IoWrite},
};
use zip::{ZipWriter, write::SimpleFileOptions};

fn letters(mut n: usize) -> String {
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26
    }
    s
}

pub(in crate::tabular) fn write(rows: &[&[Value]]) -> Result<Vec<u8>> {
    let mut xml = String::from(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    let width = rows.iter().map(|row| row.len()).max().unwrap_or_default();
    let columns: Vec<_> = (1..=width).map(letters).collect();
    for (i, row) in rows.iter().enumerate() {
        let n = i + 1;
        write!(xml, r#"<row r="{n}">"#).map_err(|_| BAD)?;
        for (j, v) in row.iter().enumerate() {
            if v.is_null() {
                continue;
            }
            let column = &columns[j];
            match v {
                Value::Number(number) => write!(xml, r#"<c r="{column}{n}"><v>{number}</v></c>"#),
                Value::Bool(b) => write!(xml, r#"<c r="{column}{n}" t="b"><v>{}</v></c>"#, u8::from(*b)),
                Value::String(s) => write!(
                    xml,
                    r#"<c r="{column}{n}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    escaped(s)
                ),
                _ => return Err(TYPE),
            }
            .map_err(|_| BAD)?;
        }
        xml.push_str("</row>");
        if xml.len() > MAX as usize {
            return Err(LIMIT);
        }
    }
    xml.push_str("</sheetData></worksheet>");
    let mut archive = ZipWriter::new(Cursor::new(vec![]));
    for (name, content) in [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
        ),
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Import" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        ("xl/worksheets/sheet1.xml", &xml),
    ] {
        archive
            .start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .map_err(|_| BAD)?;
        archive.write_all(content.as_bytes()).map_err(|_| BAD)?;
    }
    Ok(archive.finish().map_err(|_| BAD)?.into_inner())
}
