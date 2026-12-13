use super::{
    limits::{CELL, COLUMNS, ROWS},
    table::{normalize, scalar},
};
use crate::Result;
use serde_json::Value;

pub(super) fn read(bytes: &[u8]) -> Result<Value> {
    let s = std::str::from_utf8(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
        .map_err(|_| "IMPORT_CSV_UTF8_REQUIRED")?;
    let mut quoted = false;
    let mut separators = [(';', 0), (',', 0), ('\t', 0)];
    for c in s.chars() {
        if c == '"' {
            quoted = !quoted
        }
        if !quoted {
            if matches!(c, '\r' | '\n') {
                break;
            }
            for (sep, n) in &mut separators {
                if *sep == c {
                    *n += 1
                }
            }
        }
    }
    separators.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let mut rows = vec![];
    let (mut line, mut start) = (1, 1);
    let mut fields = vec![];
    let mut field = String::new();
    let mut units = 0;
    let mut chars = s.chars().peekable();
    let mut closed = false;
    quoted = false;
    loop {
        let ch = chars.next();
        if quoted {
            match ch {
                None => return Err("IMPORT_CSV_QUOTE_INVALID"),
                Some('"') if chars.peek() != Some(&'"') => {
                    quoted = false;
                    closed = true;
                    continue;
                }
                Some(c) => {
                    if c == '"' {
                        chars.next();
                    }
                    if c == '\n' || c == '\r' && chars.peek() != Some(&'\n') {
                        line += 1
                    }
                    field.push(c);
                    units += c.len_utf16()
                }
            }
        } else if ch == Some('"') && field.is_empty() && !closed {
            quoted = true
        } else if matches!(ch, None | Some('\r' | '\n')) || ch == Some(separators[0].0) {
            fields.push(Value::String(std::mem::take(&mut field)));
            closed = false;
            units = 0;
            if fields.len() > COLUMNS {
                return Err("IMPORT_COLUMN_LIMIT");
            }
            if ch != Some(separators[0].0) {
                if rows.is_empty() || fields.iter().any(|c| c != "") {
                    rows.push((start, std::mem::take(&mut fields)))
                }
                if rows.len() > ROWS {
                    return Err("IMPORT_ROW_LIMIT");
                }
                if ch.is_none() {
                    break;
                }
                if ch == Some('\r') && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                fields.clear();
                line += 1;
                start = line;
            }
        } else if let Some(c) = ch {
            if closed || c == '"' {
                return Err("IMPORT_CSV_QUOTE_INVALID");
            }
            field.push(c);
            units += c.len_utf16();
        }
        if units > CELL {
            return Err("IMPORT_CELL_LIMIT");
        }
    }
    normalize(rows, None)
}

pub(super) fn write(rows: &[&[Value]]) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    for row in rows {
        for (i, v) in row.iter().enumerate() {
            if i > 0 {
                out.push(';')
            }
            let raw = scalar(v);
            out.push('"');
            if raw.starts_with(['=', '\t', '\r', '@'])
                || raw.strip_prefix(['+', '-']).is_some_and(|r| {
                    r.is_empty()
                        || !r
                            .chars()
                            .all(|c| c.is_ascii_digit() || c.is_whitespace() || "().-".contains(c))
                })
            {
                out.push('\'')
            }
            out.push_str(&raw.replace('"', "\"\""));
            out.push('"');
        }
        out.push_str("\r\n")
    }
    out.into_bytes()
}
