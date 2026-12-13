//! Cargo checks dependencies between packages. Check the direction of imports
//! inside each core package, including grouped imports and qualified paths.
use std::{collections::BTreeSet, fs, path::Path};
use syn::{
    Ident, Item, UseTree, Visibility,
    visit::{self, Visit},
};

struct Dependencies<'a> {
    file: &'a Path,
    forbidden: &'a [&'a str],
}

impl Dependencies<'_> {
    fn check(&self, name: &Ident) {
        assert!(
            !self.forbidden.iter().any(|layer| name == layer),
            "{} depends on the {name} layer",
            self.file.display()
        );
    }
}

impl<'ast> Visit<'ast> for Dependencies<'_> {
    fn visit_use_tree(&mut self, tree: &'ast UseTree) {
        match tree {
            UseTree::Path(item) => self.check(&item.ident),
            UseTree::Name(item) => self.check(&item.ident),
            UseTree::Rename(item) => self.check(&item.ident),
            _ => {}
        }
        visit::visit_use_tree(self, tree);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        // A one-segment path can be a local binding, such as a list of services.
        if path.segments.len() > 1 {
            for segment in &path.segments {
                self.check(&segment.ident);
            }
        }
        visit::visit_path(self, path);
    }
}

fn check_imports(dir: &Path, forbidden: &[&str]) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_imports(&path, forbidden);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            let file =
                syn::parse_file(&source).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            Dependencies {
                file: &path,
                forbidden,
            }
            .visit_file(&file);
        }
    }
}

#[test]
fn domain_is_independent_and_ports_do_not_call_services() {
    let core = Path::new("../../crates/core");
    for package in ["school", "identity", "platform"] {
        let src = core.join(package).join("src");
        check_imports(&src.join("domain"), &["ports", "services"]);
        check_imports(&src.join("ports"), &["services"]);
    }
}

fn groups(package: &str, layer: &str) -> BTreeSet<String> {
    let dir = Path::new("../../crates/core")
        .join(package)
        .join("src")
        .join(layer);
    let source = fs::read_to_string(dir.join("mod.rs")).unwrap();
    syn::parse_file(&source)
        .unwrap()
        .items
        .into_iter()
        .filter_map(|item| match item {
            Item::Mod(module) if matches!(module.vis, Visibility::Public(_)) => {
                let name = module.ident.to_string();
                assert!(
                    dir.join(format!("{name}.rs")).is_file()
                        || dir.join(&name).join("mod.rs").is_file(),
                    "Missing {package}/{layer}/{name}"
                );
                Some(name)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn school_groups_match_across_layers() {
    let domain = groups("school", "domain");
    assert_eq!(domain.len(), 17);
    assert!(!domain.contains("platform"));
    assert_eq!(groups("school", "ports"), domain);
    assert_eq!(groups("school", "services"), domain);
}

#[test]
fn platform_groups_match_across_layers() {
    let expected: BTreeSet<_> = [
        "operators",
        "tenants",
        "policies",
        "onboarding",
        "integrations",
        "support",
        "monitoring",
        "projections",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    for layer in ["domain", "ports", "services"] {
        assert_eq!(groups("platform", layer), expected, "platform/{layer}");
    }
}

#[test]
fn school_adapters_follow_the_core_groups() {
    let mut groups = groups("school", "ports");
    // Both adapters also have a boundary for exchanges with the platform.
    groups.insert("platform".into());
    for index in ["http/src/handlers/mod.rs", "sqlite/src/school/mod.rs"] {
        let path = Path::new("../../crates/adapters").join(index);
        let source = fs::read_to_string(&path).unwrap();
        let modules: BTreeSet<_> = syn::parse_file(&source)
            .unwrap()
            .items
            .into_iter()
            .filter_map(|item| match item {
                Item::Mod(module) => Some(module.ident.to_string()),
                _ => None,
            })
            .collect();
        // SQLite also has database-wide modules for the schema and bootstrap.
        let missing: Vec<_> = groups.difference(&modules).collect();
        assert!(missing.is_empty(), "{index} is missing {missing:?}");
    }
}
