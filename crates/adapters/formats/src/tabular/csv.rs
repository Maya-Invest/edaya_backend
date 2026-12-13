use super::{
    limits::{CELL, COLUMNS, ROWS},
    table::{normalize, scalar},
};
use crate::Result;
use serde_json::Value;

fn delimiter(text: &str) -> char {
    let mut quoted = false;
    let mut separators = [(';', 0), (',', 0), ('\t', 0)];
    for ch in text.chars() {
        if ch == '"' {
            quoted = !quoted;
        }
        if !quoted {
            if matches!(ch, '\r' | '\n') {
                break;
            }
            for (sep, n) in &mut separators {
                if *sep == ch {
                    *n += 1;
                }
            }
        }
    }
    separators.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    separators[0].0
}

// Slice the original UTF-8 text at field boundaries. Only escaped quotes
// require rewriting a field. Count source lines separately from CSV rows.
pub(super) fn read(bytes: &[u8]) -> Result<Value> {
    let text = std::str::from_utf8(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
        .map_err(|_| "IMPORT_CSV_UTF8_REQUIRED")?;
    let sep = delimiter(text);
    let mut rows: Vec<(usize, Vec<Value>)> = vec![];
    let (mut line, mut start) = (1, 1);
    let mut fields = vec![];
    let mut chars = text.char_indices().peekable();
    let (mut begin, mut units) = (0, 0);
    let (mut quoted, mut closed, mut escaped) = (false, false, false);
    loop {
        let (pos, ch) = chars
            .next()
            .map_or((text.len(), None), |(pos, c)| (pos, Some(c)));
        if quoted {
            match ch {
                None => return Err("IMPORT_CSV_QUOTE_INVALID"),
                Some('"') if !matches!(chars.peek(), Some((_, '"'))) => {
                    quoted = false;
                    closed = true;
                }
                Some(c) => {
                    if c == '"' {
                        chars.next();
                        escaped = true;
                    }
                    if c == '\n' || c == '\r' && !matches!(chars.peek(), Some((_, '\n'))) {
                        line += 1;
                    }
                    units += c.len_utf16();
                }
            }
        } else if ch == Some('"') && pos == begin && !closed {
            quoted = true;
            begin = pos + 1;
        } else if matches!(ch, None | Some('\r' | '\n')) || ch == Some(sep) {
            let field = &text[begin..pos - usize::from(closed)];
            fields.push(Value::String(if escaped {
                field.replace("\"\"", "\"")
            } else {
                field.to_owned()
            }));
            if fields.len() > COLUMNS {
                return Err("IMPORT_COLUMN_LIMIT");
            }
            closed = false;
            escaped = false;
            units = 0;
            begin = pos + 1;
            if ch != Some(sep) {
                if rows.is_empty() || fields.iter().any(|c| c != "") {
                    let width = rows.first().map_or(fields.len(), |(_, head)| head.len());
                    rows.push((
                        start,
                        std::mem::replace(&mut fields, Vec::with_capacity(width)),
                    ));
                    if rows.len() > ROWS {
                        return Err("IMPORT_ROW_LIMIT");
                    }
                } else {
                    fields.clear();
                }
                if ch.is_none() {
                    break;
                }
                if ch == Some('\r') && matches!(chars.peek(), Some((_, '\n'))) {
                    chars.next();
                    begin += 1;
                }
                line += 1;
                start = line;
            }
        } else if let Some(c) = ch {
            if closed || c == '"' {
                return Err("IMPORT_CSV_QUOTE_INVALID");
            }
            units += c.len_utf16();
        }
        if units > CELL {
            return Err("IMPORT_CELL_LIMIT");
        }
    }
    normalize(rows, None)
}

fn formula(raw: &str) -> bool {
    raw.starts_with(['=', '\t', '\r', '@'])
        || raw.strip_prefix(['+', '-']).is_some_and(|r| {
            r.is_empty()
                || !r
                    .chars()
                    .all(|c| c.is_ascii_digit() || c.is_whitespace() || "().-".contains(c))
        })
}

pub(super) fn write(rows: &[&[Value]]) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    for row in rows {
        for (i, v) in row.iter().enumerate() {
            if i > 0 {
                out.push(';');
            }
            let raw = scalar(v);
            out.push('"');
            if formula(&raw) {
                out.push('\'');
            }
            for part in raw.split_inclusive('"') {
                out.push_str(part);
                if part.ends_with('"') {
                    out.push('"');
                }
            }
            out.push('"');
        }
        out.push_str("\r\n");
    }
    out.into_bytes()
}
