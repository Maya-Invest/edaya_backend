use super::{
    BAD, LIMIT, MAX, TYPE,
    cells::{col, texts, value},
};
use crate::{
    Result,
    tabular::{
        limits::{COLUMNS, ROWS},
        table::normalize,
    },
};
use roxmltree::{Document, ParsingOptions};
use serde_json::Value;
use std::io::{Cursor, Read};
use zip::ZipArchive;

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

pub(in crate::tabular) fn read(bytes: &[u8]) -> Result<Value> {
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
        result = Some(normalize(rows, sheet.attribute("name"))?);
    }
    result.ok_or("IMPORT_ONE_TABLE_REQUIRED")
}
