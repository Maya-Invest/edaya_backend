//! Read literals with Rust's parser so comments, escaped quotes, raw strings,
//! include_str! and concatenated CTEs have the same meaning as in the adapter.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use syn::{Expr, Lit, Macro, Token, punctuated::Punctuated, visit::Visit};

#[derive(Default)]
pub(super) struct Inventory {
    pub literals: BTreeMap<String, Vec<String>>,
    pub constants: BTreeMap<String, String>,
    files: BTreeSet<PathBuf>,
    included: BTreeSet<PathBuf>,
}

impl Inventory {
    pub fn read() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut inventory = Self::default();
        for path in ["crates/adapters/sqlite/src", "apps/cloudflare/src"] {
            let dir = root.join(path).canonicalize().unwrap();
            inventory.walk(&dir, &dir);
        }
        // The generated owner schemas include coordination and platform DDL
        // from the build script. Track those sources in the same inventory.
        let dir = root.join("crates/adapters/sqlite");
        let source = fs::read_to_string(dir.join("build.rs")).unwrap();
        Reader {
            dir: &dir,
            path: "build.rs".into(),
            inventory: &mut inventory,
        }
        .visit_file(&syn::parse_file(&source).unwrap());
        // Build-time SQLite introspection and trigger action labels are
        // never production queries. Only collect its source DDL includes.
        inventory.literals.remove("build.rs");
        assert_eq!(
            inventory.files, inventory.included,
            "SQL file outside the inventory"
        );
        inventory
    }

    fn walk(&mut self, root: &Path, dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let file = entry.unwrap().path();
            if file.is_dir() {
                self.walk(root, &file);
                continue;
            }
            match file.extension().and_then(|s| s.to_str()) {
                Some("sql") => {
                    self.files.insert(file);
                }
                Some("rs") => {
                    let source = fs::read_to_string(&file).unwrap();
                    let path = file
                        .strip_prefix(root)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .replace('\\', "/");
                    Reader {
                        dir,
                        path,
                        inventory: self,
                    }
                    .visit_file(&syn::parse_file(&source).unwrap());
                }
                _ => {}
            }
        }
    }
}

struct Reader<'a> {
    dir: &'a Path,
    path: String,
    inventory: &'a mut Inventory,
}

impl Reader<'_> {
    fn expand(&mut self, mac: &Macro) -> Option<String> {
        if mac.path.is_ident("include_str") {
            let path = match mac.parse_body::<syn::LitStr>() {
                Ok(path) => path.value(),
                // The adapter build appends the shared upload manifest to the
                // native schema. Inspect the assembled SQL used by this build.
                Err(_)
                    if self.path == "school/mod.rs"
                        && mac.tokens.to_string().contains("\"/native_school.sql\"") =>
                {
                    return Some(edaya_sqlite::SCHEMA.to_owned());
                }
                Err(_)
                    if self.path.starts_with("partition/")
                        && mac.tokens.to_string().contains("OUT_DIR") =>
                {
                    return None;
                }
                Err(e) => panic!("unhandled include in {}: {e}", self.path),
            };
            if !path.ends_with(".sql") {
                return None;
            }
            let file = self.dir.join(path).canonicalize().unwrap();
            self.inventory.included.insert(file.clone());
            return Some(fs::read_to_string(file).unwrap());
        }
        if mac.path.is_ident("concat") {
            let parts = mac
                .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
                .unwrap();
            let mut sql = String::new();
            for part in parts {
                match part {
                    Expr::Lit(lit) => {
                        if let Lit::Str(value) = lit.lit {
                            sql.push_str(&value.value())
                        }
                    }
                    Expr::Macro(m) => sql.push_str(&self.expand(&m.mac)?),
                    _ => panic!("unhandled concat in {}", self.path),
                }
            }
            return Some(sql);
        }
        None
    }

    fn add(&mut self, s: String) {
        self.inventory
            .literals
            .entry(self.path.clone())
            .or_default()
            .push(s);
    }
}

impl<'ast> Visit<'ast> for Reader<'_> {
    fn visit_item_const(&mut self, c: &'ast syn::ItemConst) {
        let name = c.ident.to_string();
        if matches!(
            name.as_str(),
            "MARKERS" | "VISIBLE" | "PROFILE_AUDIENCE" | "DELIVERY"
        ) {
            let value = match &*c.expr {
                Expr::Lit(lit) => {
                    if let Lit::Str(s) = &lit.lit {
                        s.value()
                    } else {
                        unreachable!()
                    }
                }
                Expr::Macro(m) => self.expand(&m.mac).unwrap(),
                _ => unreachable!(),
            };
            self.inventory
                .constants
                .insert(format!("{}:{name}", self.path), value);
        } else {
            syn::visit::visit_item_const(self, c);
        }
    }

    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        self.add(s.value())
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        if let Some(sql) = self.expand(mac) {
            self.add(sql);
        } else if mac.path.is_ident("format") {
            let args = mac
                .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
                .unwrap();
            for arg in &args {
                self.visit_expr(arg);
            }
        }
    }
}
