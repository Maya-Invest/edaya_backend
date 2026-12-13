use super::limits::{CELL, COLUMNS, ROWS};
use crate::Result;
use serde_json::{Value, json};

pub(super) fn scalar(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

pub(super) fn normalize(mut rows: Vec<(usize, Vec<Value>)>, sheet: Option<&str>) -> Result<Value> {
    if rows.is_empty() {
        return Err("IMPORT_TABLE_EMPTY");
    }
    if rows.len() > ROWS {
        return Err("IMPORT_ROW_LIMIT");
    }
    let (_, head) = rows.remove(0);
    let headers: Vec<_> = head.iter().map(scalar).collect();
    if headers.is_empty() || headers.len() > COLUMNS {
        return Err("IMPORT_COLUMN_LIMIT");
    }
    let mut items = Vec::new();
    for (line, mut cells) in rows {
        if cells.len() > headers.len() {
            return Err("IMPORT_ROW_WIDTH");
        }
        if cells
            .iter()
            .any(|c| c.as_str().is_some_and(|t| t.encode_utf16().count() > CELL))
        {
            return Err("IMPORT_CELL_LIMIT");
        }
        if cells.iter().all(|v| v.is_null() || v == "") {
            continue;
        }
        cells.resize(headers.len(), Value::Null);
        items.push(json!({"row":line,"cells":cells}))
    }
    let mut out = json!({"headers":headers,"rows":items});
    if let Some(s) = sheet {
        out["sheet"] = json!(s)
    }
    Ok(out)
}
