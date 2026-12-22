use super::{BAD, LIMIT, MAX, TYPE, guidance};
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
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>"#,
    );
    let headers = rows.first().ok_or(BAD)?;
    let width = rows.iter().map(|row| row.len()).max().unwrap_or_default();
    let columns: Vec<_> = (1..=width).map(letters).collect();
    if !headers.is_empty() {
        xml.push_str("<cols>");
        for (j, header) in headers.iter().enumerate() {
            let key = header.as_str().unwrap_or("");
            let n = j + 1;
            let width = guidance::width(key);
            let style = usize::from(guidance::text_column(key));
            write!(
                xml,
                r#"<col min="{n}" max="{n}" width="{width}" customWidth="1" style="{style}"/>"#
            )
            .map_err(|_| BAD)?;
        }
        xml.push_str("</cols>");
    }
    xml.push_str("<sheetData>");
    for (i, row) in rows.iter().enumerate() {
        let n = i + 1;
        if i == 0 {
            xml.push_str(r#"<row r="1" ht="23" customHeight="1">"#);
        } else {
            write!(xml, r#"<row r="{n}">"#).map_err(|_| BAD)?;
        }
        for (j, v) in row.iter().enumerate() {
            if v.is_null() {
                continue;
            }
            let column = &columns[j];
            let style = if i == 0 { r#" s="2""# } else { "" };
            match v {
                Value::Number(number) => write!(xml, r#"<c r="{column}{n}"><v>{number}</v></c>"#),
                Value::Bool(b) => write!(xml, r#"<c r="{column}{n}" t="b"><v>{}</v></c>"#, u8::from(*b)),
                Value::String(s) => write!(
                    xml,
                    r#"<c r="{column}{n}"{style} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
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
    xml.push_str("</sheetData>");
    if rows.len() > 1
        && let Some(last) = columns.last()
    {
        write!(xml, r#"<autoFilter ref="A1:{last}{}"/>"#, rows.len()).map_err(|_| BAD)?;
    }
    guidance::prompts(&mut xml, headers, &columns).map_err(|_| BAD)?;
    xml.push_str("</worksheet>");
    if xml.len() > MAX as usize {
        return Err(LIMIT);
    }
    let mut archive = ZipWriter::new(Cursor::new(vec![]));
    for (name, content) in [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#,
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
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
        ),
        ("xl/styles.xml", include_str!("styles.xml")),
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
