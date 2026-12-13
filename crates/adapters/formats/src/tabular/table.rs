use super::limits::{CELL, COLUMNS, ROWS};
use crate::Result;
use serde_json::Value;
use std::borrow::Cow;

pub(super) fn scalar(v: &Value) -> Cow<'_, str> {
    match v {
        Value::Null => Cow::Borrowed(""),
        Value::String(s) => Cow::Borrowed(s),
        Value::Bool(true) => Cow::Borrowed("true"),
        Value::Bool(false) => Cow::Borrowed("false"),
        _ => Cow::Owned(v.to_string()),
    }
}

fn header(cell: Value) -> Value {
    match cell {
        Value::String(_) => cell,
        other => Value::String(scalar(&other).into_owned()),
    }
}

pub(super) fn normalize(rows: Vec<(usize, Vec<Value>)>, sheet: Option<&str>) -> Result<Value> {
    if rows.len() > ROWS {
        return Err("IMPORT_ROW_LIMIT");
    }
    let mut rows = rows.into_iter();
    let (_, head) = rows.next().ok_or("IMPORT_TABLE_EMPTY")?;
    let width = head.len();
    if width == 0 || width > COLUMNS {
        return Err("IMPORT_COLUMN_LIMIT");
    }

    // Both readers already own the cell values. Move them into the public
    // envelope once, without serializing rows or the table a second time.
    let mut items = Vec::with_capacity(rows.len());
    for (line, mut cells) in rows {
        if cells.len() > width {
            return Err("IMPORT_ROW_WIDTH");
        }
        if cells.iter().any(|c| {
            c.as_str()
                .is_some_and(|t| t.len() > CELL && t.encode_utf16().count() > CELL)
        }) {
            return Err("IMPORT_CELL_LIMIT");
        }
        if cells.iter().all(|v| v.is_null() || v == "") {
            continue;
        }
        cells.resize(width, Value::Null);
        let mut row = serde_json::Map::new();
        row.insert("row".into(), line.into());
        row.insert("cells".into(), Value::Array(cells));
        items.push(Value::Object(row));
    }
    let mut out = serde_json::Map::new();
    out.insert(
        "headers".into(),
        Value::Array(head.into_iter().map(header).collect()),
    );
    out.insert("rows".into(), Value::Array(items));
    if let Some(s) = sheet {
        out.insert("sheet".into(), s.into());
    }
    Ok(Value::Object(out))
}
