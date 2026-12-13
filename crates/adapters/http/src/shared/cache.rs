use ring::digest::{Context, SHA256};
use std::fmt::Write;

pub fn revalidate(context: &[u8], body: &[u8], condition: Option<&str>) -> (String, bool) {
    let mut hash = Context::new(&SHA256);
    hash.update(context);
    hash.update(&[0]);
    hash.update(body);
    let mut tag = String::with_capacity(66);
    tag.push('"');
    for byte in hash.finish().as_ref() {
        write!(&mut tag, "{byte:02x}").expect("write string");
    }
    tag.push('"');
    let matched = condition.is_some_and(|header| {
        header.split(',').any(|raw| {
            let value = raw.trim();
            value == "*" || value.strip_prefix("W/").unwrap_or(value) == tag
        })
    });
    (tag, matched)
}
