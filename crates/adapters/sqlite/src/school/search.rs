//! Literal substring search inside the authorized SQLite selection.
use edaya_school::domain::read_models::directory::PLAIN;
use serde_json::{Value, json};
use std::collections::BTreeSet;

include!(concat!(env!("OUT_DIR"), "/lowercase.rs"));

/// Remove accents from a stored lowercase key. Only letters that occur in the
/// searched words can change a match, which keeps the expression shallow.
pub(super) fn plain(key: &str, words: &[String]) -> String {
    let mut text = key.to_owned();
    for (from, to) in PLAIN {
        if words.iter().any(|word| word.contains(|c| to.contains(c))) {
            text = format!("replace({text},'{from}','{}')", to.replace('\'', "''"));
        }
    }
    text
}

/// Remove every accent from a stored lowercase key, to put names in order.
pub(super) fn unaccented(key: &str) -> String {
    PLAIN.iter().fold(key.to_owned(), |text, (from, to)| {
        format!("replace({text},'{from}','{}')", to.replace('\'', "''"))
    })
}

/// SQLite handles ASCII. A non-ASCII substitution can influence a match
/// only if its output occurs in the lowercased needle.
pub(super) fn lowercase(key: &str, needle: &str, mut bind: impl FnMut(Value) -> String) -> String {
    let mut text = if needle.contains(['σ', 'ς']) {
        sigma(key, bind(json!(CASED)), bind(json!(IGNORABLE)))
    } else {
        key.to_owned()
    };
    text = format!("lower({text})");
    // A match may begin or end inside the expansion of a dotted capital I.
    if needle.contains(['i', '\u{307}']) {
        text = format!("replace({text},'İ','i\u{307}')");
    }
    let mut pairs = Vec::new();
    for ch in needle.chars().collect::<BTreeSet<_>>() {
        let start = LOWERCASE.partition_point(|&(target, _)| target < ch);
        pairs.extend(
            LOWERCASE[start..]
                .iter()
                .copied()
                .take_while(|&(target, _)| target == ch),
        );
    }
    // Cap expression depth even for a whole alphabet or many nested terms.
    if pairs.len() > 8 {
        let n = pairs.len();
        let (to, from): (String, String) = pairs.into_iter().unzip();
        let from = bind(json!(from));
        let to = bind(json!(to));
        return format!(
            "(WITH RECURSIVE substitutions(i,txt) AS (
            VALUES(0,{text}) UNION ALL
            SELECT i+1,replace(txt,substr({from},i+1,1),substr({to},i+1,1))
            FROM substitutions WHERE i<{n})
            SELECT txt FROM substitutions WHERE i={n})"
        );
    }
    for (target, source) in pairs {
        let from = bind(json!(source));
        let to = bind(json!(target));
        text = format!("replace({text},{from},{to})");
    }
    text
}

// Rust's only contextual lowercase mapping. Process one capital sigma at
// a time. Skip case-ignorable neighbors on both sides before testing whether
// a cased letter precedes it and no cased letter follows it.
fn sigma(key: &str, cased: String, ignorable: String) -> String {
    // substr stops at NUL. Escape NUL and literal backslashes as \0 and
    // \1 while splitting. Both sequences preserve uncased word boundaries.
    let escaped = format!(r"replace(json_quote(replace({key},'\','\1')), '\u0000', '\\0')->>'$'");
    let restored = r"replace(replace(json_quote(done||rest),'\\0','\u0000'),'\\1','\\')->>'$'";
    format!("CASE WHEN instr({key},'Σ') THEN (
        WITH RECURSIVE sigmas(done,rest) AS (
            VALUES('',{escaped}) UNION ALL
            SELECT done||substr(rest,1,instr(rest,'Σ')-1)||
                CASE WHEN instr({cased},nullif(substr(rtrim(done||substr(rest,1,instr(rest,'Σ')-1),{ignorable}),-1),''))
                    AND instr({cased},nullif(substr(ltrim(substr(rest,instr(rest,'Σ')+1),{ignorable}),1,1),'')) IS NOT TRUE
                THEN 'ς' ELSE 'σ' END,
                substr(rest,instr(rest,'Σ')+1)
            FROM sigmas WHERE instr(rest,'Σ'))
        SELECT {restored} FROM sigmas WHERE instr(rest,'Σ')=0)
        ELSE {key} END")
}
