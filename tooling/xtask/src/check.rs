use super::*;
use std::collections::BTreeSet;
type Ops = BTreeSet<String>;
pub fn operations(spec: &V) -> Result<Ops> {
    let mut set = Ops::new();
    for (path, methods) in spec["paths"].as_object().context("OpenAPI paths")? {
        for method in methods.as_object().context("Invalid path")?.keys() {
            if matches!(
                method.as_str(),
                "get" | "put" | "post" | "patch" | "delete" | "options" | "head" | "trace"
            ) {
                set.insert(format!("{} {path}", method.to_uppercase()));
            }
        }
    }
    Ok(set)
}
fn layers() -> Result<()> {
    let allowed = load("contracts/dependencies.json")?;
    let meta: V = serde_json::from_str(&output(&[
        "cargo",
        "metadata",
        "--locked",
        "--no-deps",
        "--format-version",
        "1",
    ])?)?;
    let mut names = BTreeSet::new();
    for p in array(&meta["packages"])? {
        let name = strval(&p["name"])?;
        names.insert(name);
        let deps = array(&allowed[name]).with_context(|| format!("Unknown package {name}"))?;
        for dep in array(&p["dependencies"])? {
            let target = strval(&dep["name"])?;
            let inner = [
                "edaya-identity",
                "edaya-school",
                "edaya-platform",
                "edaya-kernel",
            ];
            if inner.contains(&name) || name == "edaya-application" {
                let inward = target == "edaya-kernel"
                    || (name == "edaya-application" && inner.contains(&target));
                ensure!(
                    !target.starts_with("edaya-") || inward,
                    "Outward dependency {name} -> {target}"
                );
                ensure!(
                    !matches!(
                        target,
                        "rusqlite" | "worker" | "wasm-bindgen" | "reqwest" | "tokio"
                    ),
                    "Runtime dependency {target} in {name}"
                );
            }
            if name == "edaya-application-tests" {
                ensure!(
                    !matches!(
                        target,
                        "edaya-http" | "edaya-cloudflare" | "edaya-sqlite-do" | "worker"
                    ),
                    "Native test host imports {target}"
                );
            }
            ensure!(
                deps.contains(&dep["name"]),
                "Forbidden dependency {} in {name}",
                dep["name"]
            );
        }
    }
    ensure!(
        names
            == allowed
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect(),
        "Workspace dependency policy mismatch"
    );
    Ok(())
}
fn catalog(spec: &V) -> Result<()> {
    for (path, sha) in load("contracts/checksums.json")?
        .as_object()
        .context("Missing checksums")?
    {
        ensure!(digest(path)? == *sha, "Review changes to {path}")
    }
    let catalog = load("data/catalogs/permissions.json")?;
    let mut grants = vec![];
    let mut names = BTreeSet::new();
    for row in array(&catalog["items"])? {
        let permission = strval(&row["permission"])?;
        ensure!(names.insert(permission), "Duplicate permission");
        if row["scopePolicy"]["mode"] != "platform" {
            grants.push(format!(
                "{permission} {}",
                strval(&row["minimumAssurance"])?
            ))
        }
    }
    ensure!(
        fs::read_to_string("data/catalogs/owner-grants.txt")?
            .lines()
            .eq(grants),
        "Owner grant mismatch"
    );
    let values = &spec["components"]["schemas"]["PermissionCatalogEntry"]["properties"]["permission"]
        ["enum"];
    ensure!(
        names == array(values)?.iter().map(strval).collect::<Result<_>>()?,
        "Permission contract mismatch"
    );
    Ok(())
}
// Translate the OpenAPI 3 nullable extension and exclusive bounds before
// compiling all example responses together, sharing one reference graph.
fn normalize(v: &mut V) {
    match v {
        V::Array(a) => a.iter_mut().for_each(normalize),
        V::Object(o) => {
            if let Some(a) = o.get("allOf").and_then(V::as_array)
                && a.len() == 2
                && a[0].get("$ref").is_some()
                && a[1] == json!({"nullable":true})
            {
                let pair = json!([a[0],{"type":"null"}]);
                o.remove("allOf");
                o.insert("anyOf".into(), pair);
            }
            for (key, flag) in [
                ("minimum", "exclusiveMinimum"),
                ("maximum", "exclusiveMaximum"),
            ] {
                if let Some(exclusive) = o.get(flag).and_then(V::as_bool) {
                    o.remove(flag);
                    if exclusive && let Some(l) = o.remove(key) {
                        o.insert(flag.into(), l);
                    }
                }
            }
            for child in o.values_mut() {
                normalize(child)
            }
            if o.get("nullable") == Some(&V::Bool(true)) && o.contains_key("type") {
                o.remove("nullable");
                let schema = std::mem::take(o);
                *v = json!({"anyOf":[schema,{"type":"null"}]});
            }
        }
        _ => {}
    }
}
// Use concrete paths in the fixtures and resolve them against the reviewed
// route templates. Keep parameter matching confined to a single path segment.
fn matches_route(pattern: &str, route: &str) -> bool {
    let mut parts = route.split('/');
    pattern.split('/').all(|key| {
        parts.next().is_some_and(|value| {
            key == value || (!value.is_empty() && key.starts_with('{') && key.ends_with('}'))
        })
    }) && parts.next().is_none()
}

fn dispatch_cases(examples: &Ops, denied: &std::collections::BTreeMap<String, V>) -> Result<()> {
    let mut expected = examples.clone();
    let adapters = load("contracts/adapter-operations.json")?;
    for (key, tests) in adapters.as_object().context("Missing adapter test index")? {
        ensure!(
            expected.remove(key) && !array(tests)?.is_empty(),
            "Invalid adapter operation {key}"
        );
        for file in array(tests)? {
            let name = strval(file)?;
            ensure!(
                name.ends_with(".rs") && Path::new(name).is_file(),
                "Missing adapter test {name}"
            );
        }
    }
    let patterns: Vec<_> = expected.iter().filter(|op| op.contains('{')).collect();
    let mut actual = Ops::new();
    let mut rejections = Ops::new();
    let mut requests = 0;
    for line in BufReader::new(fs::File::open(
        "testing/backend/fixtures/contracts/dispatch.jsonl",
    )?)
    .lines()
    {
        let row: V = serde_json::from_str(&line?)?;
        let Some(req) = row.get("request") else {
            continue;
        };
        requests += 1;
        let path = strval(&req["path"])?.split('?').next().unwrap();
        let key = format!("{} {path}", strval(&req["method"])?);
        if let Some(g) = denied.get(&key) {
            ensure!(
                row["status"] == g["status"] && row["expected"]["code"] == g["code"],
                "Wrong rejection for {key}"
            );
            rejections.insert(key);
        } else if row["status"] == 200 {
            if expected.contains(&key) {
                actual.insert(key);
            } else {
                let mut candidates = patterns.iter().filter(|p| matches_route(p, &key));
                let matched = candidates
                    .next()
                    .with_context(|| format!("Unmapped dispatch: {key}"))?;
                ensure!(candidates.next().is_none(), "Ambiguous dispatch {key}");
                actual.insert(matched.to_string());
            }
        }
    }
    ensure!(
        actual == expected,
        "Missing dispatch cases: {:?}",
        expected.difference(&actual).collect::<Vec<_>>()
    );
    ensure!(
        rejections.iter().eq(denied.keys()),
        "Missing required rejection"
    );
    println!(
        "{requests} native requests, {} successful dispatch operations, {} separately tested adapter operations",
        actual.len(),
        examples.len() - actual.len()
    );
    Ok(())
}

fn contracts(mut spec: V) -> Result<()> {
    let all = operations(&spec)?;
    let workflows = load("contracts/workflows.json")?;
    let mut successful = Ops::new();
    let mut native = Ops::new();
    for (name, case) in workflows.as_object().context("Missing workflows")? {
        let tests = array(&case["tests"])?;
        ensure!(
            !tests.is_empty() && !array(&case["operations"])?.is_empty(),
            "Empty workflow {name}"
        );
        for path in tests {
            ensure!(
                Path::new(strval(path)?).is_file(),
                "Missing test for {name}"
            )
        }
        let native_tests = if case["nativeOnly"] == true {
            let mut sources = String::new();
            for path in tests {
                let path = strval(path)?;
                ensure!(path.ends_with(".rs"), "Expected a Rust test for {name}");
                sources.push_str(&fs::read_to_string(path)?);
            }
            Some(sources)
        } else {
            None
        };
        for op in array(&case["operations"])? {
            let key = strval(op)?;
            ensure!(all.contains(key), "Unknown operation {key}");
            successful.insert(key.into());
            if let Some(source) = &native_tests {
                let path = key
                    .split_once(" /core/")
                    .context("Invalid native entry")?
                    .1
                    .trim_end_matches("{id}");
                ensure!(source.contains(path), "Missing native dispatch test {path}");
                native.insert(key.into());
            }
        }
    }
    let refs: Ops = serde_json::from_value(load("contracts/client-operations.json")?)?;
    let mut classified = Ops::new();
    let mut denied = std::collections::BTreeMap::new();
    for (_, group) in load("contracts/operation-review.json")?
        .as_object()
        .context("Missing review")?
    {
        ensure!(
            !strval(&group["evidence"])?.is_empty() && !array(&group["operations"])?.is_empty(),
            "Empty review"
        );
        for op in array(&group["operations"])? {
            let k = strval(op)?;
            ensure!(
                all.contains(k) && !successful.contains(k) && classified.insert(k.into()),
                "Incorrect classification {k}"
            );
            if group["classification"] == "expected-rejection" {
                ensure!(refs.contains(k), "Missing client entry");
                denied.insert(k.to_string(), group.clone());
            } else {
                ensure!(!refs.contains(k), "Uncovered client operation {k}");
            }
        }
    }
    ensure!(
        refs.is_subset(&all) && classified.len() + successful.len() == all.len(),
        "Incomplete contract coverage"
    );
    let denied_dispatch = denied.clone();
    let mut props = json!({});
    let mut examples = json!({});
    let mut seen = Ops::new();
    for line in BufReader::new(fs::File::open(
        "testing/backend/fixtures/contracts/responses.jsonl",
    )?)
    .lines()
    {
        let row: V = serde_json::from_str(&line?)?;
        let key = strval(&row["operation"])?;
        let (method, path) = key.split_once(' ').context("Invalid operation")?;
        let status = row["status"].as_u64().context("Invalid status")?;
        if let Some(g) = denied.remove(key) {
            ensure!(
                row["status"] == g["status"] && row["response"]["code"] == g["code"],
                "Rejection changed: {key}"
            );
        } else {
            ensure!(
                seen.insert(key.into()) && successful.contains(key),
                "Unexpected or duplicate case {key}"
            );
            ensure!(
                (200..300).contains(&status)
                    || (status == 302 && path == "/core/files/{attachmentId}/content"),
                "Unexpected response {key}"
            );
        }
        if path == "/core/files/memory/{storageKey}" || status == 302 {
            continue;
        }
        let schema = &spec["paths"][path][method.to_lowercase()]["responses"][status.to_string()]["content"]
            ["application/json"]["schema"];
        if schema.is_null() && status >= 400 {
            continue;
        }
        ensure!(!schema.is_null(), "Missing response schema {key}");
        props[key] = schema.clone();
        examples[key] = row["response"].clone();
    }
    ensure!(
        denied.is_empty() && seen.union(&native).eq(successful.iter()),
        "Incomplete contract cases"
    );
    dispatch_cases(&seen, &denied_dispatch)?;
    let mut schema =
        json!({"type":"object","properties":props,"components":spec["components"].take()});
    normalize(&mut schema);
    let validator = jsonschema::draft7::new(&schema)
        .map_err(|e| anyhow::anyhow!("Invalid contract at {}: {e}", e.schema_path))?;
    let problems: Vec<_> = validator
        .iter_errors(&examples)
        .take(8)
        .map(|e| format!("{}: {}", e.instance_path, e))
        .collect();
    ensure!(
        problems.is_empty(),
        "Response mismatches: {}",
        problems.join("\n")
    );
    println!(
        "{} operations, {} workflow groups, {} response examples, {} native operations, {} reviewed",
        all.len(),
        workflows.as_object().unwrap().len(),
        seen.len(),
        native.len(),
        classified.len()
    );
    Ok(())
}
pub fn verify() -> Result<()> {
    layers()?;
    let spec = load(CONTRACT)?;
    cutover::verify(&spec)?;
    catalog(&spec)?;
    contracts(spec)?;
    seed::recipe()?;
    seed::binding()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nullable_refs_and_bounds() {
        let mut schema = json!({"definitions":{"row":{"type":"integer","minimum":0,"exclusiveMinimum":true}},"allOf":[{"$ref":"#/definitions/row"},{"nullable":true}]});
        normalize(&mut schema);
        let v = jsonschema::draft7::new(&schema).unwrap();
        assert!(v.is_valid(&V::Null) && v.is_valid(&json!(1)) && !v.is_valid(&json!(0)));
    }
}
