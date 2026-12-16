//! Compile one resolver from the reviewed operation inventory. Ownership is a
//! routing decision only. Only an existing handler can authorize a request.
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::PathBuf,
};
const OPERATIONS: &str = include_str!("../../docs/durable-objects/operations.csv");

fn main() {
    let mut exact = BTreeMap::new();
    let mut patterns = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for row in OPERATIONS.lines().skip(1) {
        let cells: Vec<_> = row.split(',').collect();
        assert_eq!(cells.len(), 11);
        let (method, path, owner, family) = (cells[0], cells[1], cells[3], cells[5]);
        let pattern = path
            .split('/')
            .map(|p| if p.starts_with('{') { "{}" } else { p })
            .collect::<Vec<_>>()
            .join("/");
        assert!(seen.insert((method, pattern)), "Duplicate {method} {path}");
        let entry =
            format!("(({method:?},{path:?}),Route{{owner:Lead::{owner},family:{family:?}}}),\n");
        if path.contains('{') {
            patterns.insert(entry);
        } else {
            exact.insert((method, path), entry);
        }
    }
    let data = format!(
        "const EXACT:&[Entry]=&[{}];\nconst PATTERNS:&[Entry]=&[{}];\n",
        exact.into_values().collect::<String>(),
        patterns.into_iter().collect::<String>()
    );
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("routes.rs"),
        data,
    )
    .unwrap();
}
