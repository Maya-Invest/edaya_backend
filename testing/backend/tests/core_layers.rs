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

#[test]
fn shared_workflows_are_independent_of_drivers_and_hosts() {
    let forbidden = [
        "edaya_http",
        "edaya_cloudflare",
        "edaya_sqlite",
        "edaya_sqlite_do",
        "edaya_sqlite_native",
        "edaya_crypto",
        "rusqlite",
        "worker",
        "wasm_bindgen",
    ];
    check_imports(Path::new("../../crates/application/src"), &forbidden);
    for package in ["school", "platform", "identity"] {
        let mut core = forbidden.to_vec();
        core.push("edaya_application");
        check_imports(
            &Path::new("../../crates/core").join(package).join("src"),
            &core,
        );
    }
}

#[test]
fn all_public_families_have_a_transaction_owner() {
    let mut owners = BTreeSet::new();
    for line in include_str!("../../../crates/application/boundaries.tsv")
        .lines()
        .skip(1)
    {
        let cells: Vec<_> = line.split('\t').collect();
        assert_eq!(cells.len(), 5);
        assert!(cells.iter().all(|field| !field.trim().is_empty()));
        assert!(owners.insert(cells[0]));
    }
    let operations = include_str!("../../../docs/durable-objects/operations.csv");
    let families = operations
        .lines()
        .skip(1)
        .map(|row| row.split(',').nth(5).unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(families, owners);
}

fn collect_private(dir: &Path, names: &mut BTreeSet<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_private(&path, names);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(path).unwrap();
            for literal in source.split('"') {
                if let Some(name) = literal.strip_prefix("internal-")
                    && !name.ends_with('-')
                    && name.chars().all(|c| c == '-' || c.is_ascii_alphanumeric())
                {
                    names.insert(name.to_owned());
                }
            }
        }
    }
}
#[test]
fn private_command_inventory_covers_worker_and_http() {
    let mut actual = BTreeSet::new();
    let root = Path::new("../../apps/cloudflare/src");
    collect_private(root, &mut actual);
    collect_private(Path::new("../../crates/adapters/http/src"), &mut actual);
    for (path, ty, group) in [
        ("runtime/partition.rs", "Command", "partition"),
        ("runtime/identity/owner.rs", "Action", "identity"),
    ] {
        let syntax = syn::parse_file(&fs::read_to_string(root.join(path)).unwrap()).unwrap();
        for item in syntax.items {
            if let Item::Enum(item) = item
                && item.ident == ty
            {
                for variant in item.variants {
                    actual.insert(format!("{group}.{}", variant.ident));
                }
            }
        }
    }
    let mut expected = BTreeSet::new();
    let mut workflows = std::collections::BTreeMap::new();
    for row in include_str!("../../../crates/application/private.tsv")
        .lines()
        .skip(1)
    {
        let cells: Vec<_> = row.split('\t').collect();
        assert_eq!(cells.len(), 3);
        for key in cells[1].split_whitespace() {
            assert!(workflows.insert(key, cells[1]).is_none(), "duplicate {key}");
            if key != "scheduled" && !key.starts_with("queue.") && !key.starts_with("alarm.") {
                expected.insert(key.to_owned());
            }
        }
    }
    assert_eq!(actual, expected);
    // A complete command list can still assign recovery to the wrong owner.
    for (command, trigger) in [
        ("project-revocation", "alarm.Account"),
        ("language-copy", "alarm.Account"),
        ("school-changes", "alarm.School"),
        ("operation-retry", "alarm.Platform"),
        ("transfer-resume", "scheduled"),
        ("queue.recover", "scheduled"),
    ] {
        assert_eq!(
            workflows[command], workflows[trigger],
            "{command} needs {trigger}"
        );
    }
}

/// Drivers can pass transaction-scoped stores to use cases. Reading a
/// repository directly in a handler would bypass the non-HTTP entry point.
#[test]
fn drivers_delegate_school_policy_and_http_handlers_do_not_query_repositories() {
    struct Driver<'a> {
        path: &'a Path,
        http: bool,
    }
    impl<'ast> Visit<'ast> for Driver<'_> {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            let direct = self.http
                && matches!(call.receiver.as_ref(),syn::Expr::Path(p) if p.path.is_ident("repo"));
            let policy = matches!(
                call.method.to_string().as_str(),
                "require_staff"
                    | "require_teacher"
                    | "require_guardian"
                    | "school_grant"
                    | "class_access"
                    | "log_attempt"
                    | "seen"
            );
            assert!(
                !direct && !policy,
                "{} calls {} directly",
                self.path.display(),
                call.method
            );
            visit::visit_expr_method_call(self, call);
        }
    }
    fn check(dir: &Path, http: bool) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path, http);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let source = fs::read_to_string(&path).unwrap();
                let file = syn::parse_file(&source).unwrap();
                Driver { path: &path, http }.visit_file(&file);
            }
        }
    }
    check(Path::new("../../crates/adapters/http/src"), true);
    check(Path::new("../../apps/cloudflare/src/runtime"), false);
}
