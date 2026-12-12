use super::*;
use roxmltree::{Document, Node, ParsingOptions};
use std::io::{Cursor, Read, Write as IoWrite};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const BAD: &str = "IMPORT_XLSX_INVALID";
const LIMIT: &str = "IMPORT_WORKBOOK_LIMIT";
const TYPE: &str = "IMPORT_CELL_TYPE_UNSUPPORTED";
const MAX: u64 = 8 << 20;
fn xml(input: &str) -> Result<Document<'_>> {
    Document::parse_with_options(
        input,
        ParsingOptions {
            nodes_limit: 300_000,
            ..Default::default()
        },
    )
    .map_err(|_| BAD)
}
fn read_text(file: &mut impl Read, size: u64) -> Result<String> {
    let mut data = String::new();
    file.take(MAX + 1)
        .read_to_string(&mut data)
        .map_err(|_| BAD)?;
    if data.len() as u64 != size || data.contains("<!DOCTYPE") || data.contains("<!ENTITY") {
        return Err(LIMIT);
    }
    Ok(data)
}
fn texts(n: Node) -> String {
    n.descendants()
        .filter(|v| v.has_tag_name("t"))
        .filter_map(|v| v.text())
        .collect()
}
fn col(reference: &str) -> Result<usize> {
    let mut i = 0;
    for b in reference.bytes().take_while(u8::is_ascii_uppercase) {
        i = i * 26 + usize::from(b - b'A' + 1);
        if i > COLUMNS {
            return Err(LIMIT);
        }
    }
    i.checked_sub(1).ok_or(BAD)
}
fn value(c: Node, strings: &[String], styles: &[String], epoch: bool) -> Result<Value> {
    if c.children().any(|v| v.has_tag_name("f")) {
        return Err(TYPE);
    }
    if c.attribute("t") == Some("inlineStr") {
        return Ok(json!(texts(c)));
    }
    let Some(s) = c
        .children()
        .find(|v| v.has_tag_name("v"))
        .and_then(|v| v.text())
    else {
        return Ok(Value::Null);
    };
    match c.attribute("t").unwrap_or("n") {
        "s" => Ok(json!(
            strings
                .get(s.parse::<usize>().map_err(|_| BAD)?)
                .ok_or(BAD)?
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
                return Ok(json!(format!(
                    "{:0>width$}",
                    n.to_string(),
                    width = style.len()
                )));
            }
            if style == "date"
                || style.to_ascii_lowercase().contains(['y', 'd']) && !style.contains('"')
            {
                let base = if epoch { (1904, 1, 1) } else { (1899, 12, 30) };
                let date = chrono::NaiveDate::from_ymd_opt(base.0, base.1, base.2)
                    .and_then(|base| base.checked_add_days(chrono::Days::new(n.floor() as u64)))
                    .ok_or(BAD)?;
                return Ok(json!(date.to_string()));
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
pub(super) fn read(bytes: &[u8]) -> Result<Value> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| BAD)?;
    if zip.len() > 500 || zip.is_empty() {
        return Err(LIMIT);
    }
    let mut total = 0;
    let mut files = std::collections::HashMap::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|_| BAD)?;
        let name = file.name().to_owned();
        let size = file.size();
        if file.encrypted()
            || size > MAX
            || name.contains("..")
            || name.starts_with('/')
            || file.enclosed_name().is_none()
        {
            return Err(LIMIT);
        }
        total += size;
        if total > 32 << 20 {
            return Err(LIMIT);
        }
        if name.ends_with(".xml") || name.ends_with(".rels") {
            files.insert(name, read_text(&mut file, size)?);
        }
    }
    let wb = xml(files.get("xl/workbook.xml").ok_or(BAD)?)?;
    let epoch = wb.descendants().any(|v| {
        v.has_tag_name("workbookPr") && matches!(v.attribute("date1904"), Some("1" | "true"))
    });
    let rel = xml(files.get("xl/_rels/workbook.xml.rels").ok_or(BAD)?)?;
    let mut strings = vec![];
    if let Some(text) = files.get("xl/sharedStrings.xml") {
        strings.extend(
            xml(text)?
                .descendants()
                .filter(|n| n.has_tag_name("si"))
                .map(texts),
        );
    }
    let mut styles = vec![];
    if let Some(text) = files.get("xl/styles.xml") {
        let doc = xml(text)?;
        let formats = doc
            .descendants()
            .filter(|n| n.has_tag_name("numFmt"))
            .filter_map(|n| Some((n.attribute("numFmtId")?, n.attribute("formatCode")?)))
            .collect::<std::collections::HashMap<_, _>>();
        for xf in doc.descendants().filter(|n| {
            n.has_tag_name("xf") && n.parent().is_some_and(|p| p.has_tag_name("cellXfs"))
        }) {
            let id = xf.attribute("numFmtId").unwrap_or("");
            let code = match id.parse::<u32>() {
                Ok(14..=22 | 27..=36 | 45..=47 | 50..=58) => "date",
                Ok(1) => "0",
                _ => formats.get(id).copied().unwrap_or(""),
            };
            styles.push(code.to_owned());
        }
    }
    let mut result = None;
    let mut expanded = 0;
    for sheet in wb.descendants().filter(|n| n.has_tag_name("sheet")) {
        let id = sheet
            .attributes()
            .find(|a| a.name() == "id")
            .ok_or(BAD)?
            .value();
        let target = rel
            .descendants()
            .find(|r| r.attribute("Id") == Some(id))
            .and_then(|n| n.attribute("Target"))
            .ok_or(BAD)?;
        let key = target
            .strip_prefix('/')
            .map(str::to_string)
            .unwrap_or_else(|| format!("xl/{target}"));
        let doc = xml(files.get(&key).ok_or(BAD)?)?;
        if doc.descendants().any(|n| n.has_tag_name("hyperlink")) {
            return Err(TYPE);
        }
        let mut rows = vec![];
        let mut width = 0;
        for row in doc.descendants().filter(|n| n.has_tag_name("row")) {
            let pos = row
                .attribute("r")
                .map_or(Ok(rows.len() + 1), str::parse)
                .map_err(|_| BAD)?;
            if pos <= rows.len() || pos > ROWS {
                return Err(LIMIT);
            }
            let mut cells = vec![];
            for c in row.children().filter(|v| v.has_tag_name("c")) {
                let idx = c.attribute("r").map_or(Ok(cells.len()), col)?;
                if idx >= COLUMNS || idx < cells.len() {
                    return Err(LIMIT);
                }
                let v = value(c, &strings, &styles, epoch)?;
                expanded += v.as_str().map_or(0, str::len);
                if expanded > MAX as usize {
                    return Err(LIMIT);
                }
                cells.resize(idx, Value::Null);
                cells.push(v)
            }
            if cells.iter().all(Value::is_null) {
                continue;
            }
            width = width.max(cells.len());
            if width * pos > 400_000 {
                return Err(LIMIT);
            }
            rows.push((pos, cells))
        }
        if width == 0 {
            continue;
        }
        if result.is_some() {
            return Err("IMPORT_ONE_TABLE_REQUIRED");
        }
        if rows[0].0 != 1 {
            return Err("IMPORT_TABLE_EMPTY");
        }
        rows[0].1.resize(width, Value::Null);
        result = Some(table(rows, sheet.attribute("name"))?);
    }
    result.ok_or("IMPORT_ONE_TABLE_REQUIRED")
}
fn letters(mut n: usize) -> String {
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26
    }
    s
}
pub(super) fn write(rows: &[&[Value]]) -> Result<Vec<u8>> {
    let mut xml = String::from(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (i, row) in rows.iter().enumerate() {
        let n = i + 1;
        write!(xml, r#"<row r="{n}">"#).map_err(|_| BAD)?;
        for (j, v) in row.iter().enumerate() {
            if v.is_null() {
                continue;
            }
            let r = format!("{}{n}", letters(j + 1));
            match v {
                Value::Number(number) => write!(xml, r#"<c r="{r}"><v>{number}</v></c>"#),
                Value::Bool(b) => write!(xml, r#"<c r="{r}" t="b"><v>{}</v></c>"#, u8::from(*b)),
                Value::String(s) => write!(
                    xml,
                    r#"<c r="{r}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    escape(s)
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
