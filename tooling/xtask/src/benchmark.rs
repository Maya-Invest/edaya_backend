//! API benchmarks against an isolated Worker or a read-only staging fixture.
use super::*;
use std::io::Read;
mod imports;

const SCHOOL: &str = "sch-edaya-ci-cocody";
const ROLES: [(&str, &str, &str); 3] = [
    ("staff", "ci-st8", "a.kone@ecole-ci.edaya.dev"),
    ("teacher", "ci-t1", "a.toure@ecole-ci.edaya.dev"),
    ("guardian", "ci-g1", "m.kone@mail.ci"),
];
const STAGING: &str = "https://staging.api-rs.edayaplus.com";

fn local_base(base: &str) -> bool {
    matches!(base, "http://127.0.0.1:14982" | "http://127.0.0.1:14989")
}

fn session(client: &ureq::Agent, base: &str, email: &str) -> Result<V> {
    let post = |path: &str, data: V| -> Result<V> {
        Ok(client
            .post(&format!("{base}/auth/edaya/{path}"))
            .set("x-edaya-client", "native")
            .set("origin", "http://127.0.0.1:14173")
            .send_json(data)?
            .into_json()?)
    };
    let challenge = post("otp/start", json!({"kind":"email","value":email}))?["challenge"].take();
    let otp = post("testing/otp", json!({"challenge":challenge}))?["otp"].take();
    let login = post("otp/verify", json!({"challenge":challenge,"code":otp}))?;
    Ok(json!(strval(&login["token"])?))
}
fn refresh(client: &ureq::Agent, store: &mut V) -> Result<()> {
    for (role, _, _) in ROLES {
        let actor = &mut store[role];
        let base = strval(&actor["base"])?;
        ensure!(local_base(base), "Local tokens only");
        let data: V = client
            .post(&format!("{base}/auth/edaya/access-token"))
            .set("x-edaya-client", "native")
            .set(
                "authorization",
                &format!("Bearer {}", strval(&actor["renewal"])?),
            )
            .send_json(json!({"resource":base}))?
            .into_json()?;
        actor["accessToken"] = json!(strval(&data["accessToken"])?);
    }
    Ok(())
}
fn validate_store(store: &V) -> Result<()> {
    for (role, id, _) in ROLES {
        let actor = &store[role];
        ensure!(
            actor["base"] == STAGING
                && actor["schoolId"] == SCHOOL
                && actor["year"] == "2025-ci"
                && actor["kind"] == role
                && actor["actorId"] == id
                && !strval(&actor["accessToken"])?.is_empty(),
            "Expected staging demo {role} credentials"
        );
    }
    Ok(())
}
fn valid(name: &str, d: &V, body: &V) -> bool {
    let count = |key: &str| d[key].as_array().map_or(0, Vec::len);
    match name {
        "Session restore" => d["user"]["id"].is_string(),
        "Access token" => d["accessToken"].is_string(),
        "Profiles" => d["profiles"].as_array().is_some_and(|p| {
            p.iter()
                .any(|v| v["schoolId"] == SCHOOL && v["actorId"] == "ci-st8")
        }),
        "Permissions" => count("grants") > 0,
        "Shell counts" => {
            d["studentCount"] == 30 && d["guardianCount"] == 21 && d["teacherCount"] == 5
        }
        "Staff context" => count("classes") == 5 && d["counts"]["studentCount"] == 30,
        "Dashboard" => d["kpis"]["studentCount"] == 30 && count("classRiskRows") == 5,
        "Students" => count("rows") == 30 && d["total"].as_u64().unwrap_or_default() >= 30,
        "Student search" => count("rows") == 1 && d["total"] == 1,
        "Teachers" => count("teachers") == 5,
        "Guardians" => count("guardiansRaw") == 21 && count("linksRaw") == 30,
        "Assignments" => count("assignments") == 8,
        "Roster" => count("students") == 6,
        "Timetable" => d["teacherId"] == "ci-t1" && count("events") == 2,
        "Children" => count("children") == 2 && count("enrollments") == 2,
        "Family home" => !d["highlights"].is_null() && count("events") == 2,
        "Child timetable" => d["studentId"] == "ci-s1" && count("events") == 5,
        "Teacher edit" => d["id"] == "ci-t1" && d["phone"] == body["phone"],
        "Register student" => d["id"].is_string(),
        "Balance" => d["studentId"] == "ci-s1",
        "Inbox" => d["items"].is_array(),
        "Open thread" => d["id"].is_string(),
        "Thread" => d["conversation"]["id"] == body["conversationId"],
        "Attendance" => d["classGroupId"] == "ci-6b",
        _ => false,
    }
}
fn sample(client: &ureq::Agent, store: &V, case: &V, i: usize) -> Result<(f64, usize, V)> {
    let a = &store[strval(&case["role"])?];
    let path = strval(&case["path"])?;
    let base = strval(&a["base"])?;
    let auth = path.starts_with("/auth/");
    ensure!(
        local_base(base) || (base == STAGING && read_only(path)),
        "Unsafe benchmark target"
    );
    let mut body = case["body"].clone();
    let name = strval(&case["name"])?;
    if name == "Access token" {
        body["resource"] = json!(base);
    }
    if name == "Teacher edit" && i % 2 == 1 {
        body["phone"] = json!("0102030405");
    }
    if name == "Open thread" || name == "Attendance" {
        body["requestId"] = json!(format!("profile-{name}-{i}"));
    }
    if name == "Attendance" {
        body["occurrence"]["date"] = json!(format!("2026-10-{:02}", 5 + 7 * (i / 5) + i % 5));
    }
    let token = strval(&a[if auth { "renewal" } else { "accessToken" }])?;
    let mut req = client
        .request(
            if body.is_null() { "GET" } else { "POST" },
            &format!("{base}{path}"),
        )
        .set("authorization", &format!("Bearer {token}"));
    if auth {
        req = req.set("x-edaya-client", "native");
    } else {
        for (k, v) in [
            ("actor-kind", "kind"),
            ("actor-id", "actorId"),
            ("school-id", "schoolId"),
            ("academic-year-id", "year"),
        ] {
            req = req.set(&format!("x-{k}"), strval(&a[v])?);
        }
    }
    let start = Instant::now();
    let res = response(if body.is_null() {
        req.call()
    } else {
        req.send_json(&body)
    })?;
    if res.status() != 200 {
        // Keep the sample visible without logging a request, token or body.
        eprintln!("Benchmark {name} sample {i} returned HTTP {}", res.status());
        bail!("HTTP {}", res.status());
    }
    let mut bytes = Vec::new();
    res.into_reader().read_to_end(&mut bytes)?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    let d: V = serde_json::from_slice(&bytes)?;
    ensure!(valid(name, &d, &body), "Unexpected {name} response");
    Ok((elapsed, bytes.len(), d))
}
fn read_only(path: &str) -> bool {
    [
        "/core/queries/get-",
        "/core/directory/",
        "/core/authorization/",
        "/core/guardian/child-choices",
    ]
    .iter()
    .any(|s| path.starts_with(s))
        && !path.contains("..")
}
fn percentile(sorted: &[f64], p: usize) -> Option<f64> {
    sorted
        .get((sorted.len() * p).div_ceil(100).saturating_sub(1))
        .copied()
}
fn block(
    client: &ureq::Agent,
    store: &V,
    cases: &[&V],
    n: usize,
    concurrency: usize,
    label: &str,
) -> V {
    let start = Instant::now();
    let results = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..concurrency)
            .map(|offset| {
                scope.spawn(move || {
                    (offset..n)
                        .step_by(concurrency)
                        .map(|i| {
                            sample(client, store, cases[i % cases.len()], i)
                                .map(|(ms, size, _)| (ms, size))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|t| t.join().expect("sample thread"))
            .collect::<Vec<_>>()
    });
    let elapsed = start.elapsed().as_secs_f64();
    let mut ms = vec![];
    let mut bytes = 0;
    for (time, size) in results.into_iter().flatten() {
        ms.push(time);
        bytes += size;
    }
    ms.sort_by(f64::total_cmp);
    let row = json!({
        "name": label, "concurrency": concurrency, "requests": n,
        "errors": n - ms.len(), "bytes": bytes,
        "successPerSecond": ms.len() as f64 / elapsed,
        "p50Ms": percentile(&ms, 50),
        "p95Ms": percentile(&ms, 95),
        "p99Ms": percentile(&ms, 99),
    });
    println!("{row}");
    row
}
pub(super) fn local_actors(client: &ureq::Agent, ready: &V) -> Result<V> {
    let base = strval(&ready["url"])?;
    ensure!(local_base(base), "Expected loopback fixture");
    let mut value = json!({});
    for (role, id, email) in ROLES {
        value[role] = json!({
            "base": base, "kind": role, "actorId": id,
            "schoolId": SCHOOL, "year": "2025-ci",
            "renewal": session(client, base, email)?,
        });
    }
    refresh(client, &mut value)?;
    Ok(value)
}

// Run sequentially so the receiver counters include nested calls for one
// workload at a time. Keep setup, first visits and warm samples separate.
fn profile_objects(label: &str, students: Option<u64>) -> Result<()> {
    let (mut bridge, ready) = worker::launch(label, 14982, true)?;
    let client = agent();
    let store = local_actors(&client, &ready)?;
    let mut profile = json!({});
    let mut counters = || bridge.send(&json!({"take":true}));
    let setup = counters()?;
    if students.is_some() {
        profile["registration"] = setup["registration"].clone();
        profile["limiter"] = setup["DeliveryLimiter"].clone();
    }
    let mut cases = array(&load("testing/benchmarks/workloads.json")?)?.to_vec();
    cases.extend([
        json!({"name":"Balance","role":"staff","path":"/core/queries/get-student-finance-summary",
               "body":{"academicYearId":"2025-ci","studentId":"ci-s1"}}),
        json!({"name":"Inbox","role":"guardian","path":"/core/queries/list-conversations","body":{}}),
        json!({"name":"Attendance","role":"staff","path":"/core/commands/save-attendance-draft",
               "body":{"expectedVersion":0,"occurrence":{"kind":"daily","classGroupId":"ci-6b"},
                       "entries":[{"status":"absent","studentId":"ci-s7"}]}}),
        json!({"name":"Open thread","role":"guardian","path":"/core/commands/start-conversation",
               "body":{"destination":"teacher","studentId":"ci-s1","teacherId":"ci-t1",
                       "subject":"School trip","body":"What time?"}}),
        json!({"name":"Thread","role":"guardian","path":"/core/queries/get-conversation","body":{}}),
    ]);
    let mut thread = V::Null;
    for case in &mut cases {
        if case["name"] == "Thread" {
            case["body"]["conversationId"] = thread.clone();
        }
        let name = strval(&case["name"])?;
        if students.is_some()
            && !matches!(
                name,
                "Students" | "Assignments" | "Balance" | "Inbox" | "Open thread" | "Thread"
            )
        {
            continue;
        }
        let (_, _, result) = sample(&client, &store, case, 5)?;
        if let Some(n) = students
            && name == "Students"
        {
            ensure!(result["total"] == n, "Unexpected roster size");
        }
        if name == "Open thread" {
            thread = result["id"].clone();
        }
        let first = counters()?;
        if students.is_some() {
            profile[name] = first;
            if name == "Open thread" {
                sample(&client, &store, case, 6)?;
                profile["Second thread"] = counters()?;
            } else if name == "Thread" {
                sample(&client, &store, case, 6)?;
                profile["Warm thread"] = counters()?;
            }
            continue;
        }
        let mut warm = vec![];
        for index in 0..5 {
            sample(&client, &store, case, index)?;
            let row = counters()?;
            ensure!(
                row["Account"]["calls"].as_u64().is_some(),
                "Missing Account calls for {name}"
            );
            warm.push(row);
        }
        profile[name] = json!({"first":first, "warm":warm});
    }
    save(format!(".local/bench/{label}.json"), &profile)
}

pub fn run_bench(args: &[&str]) -> Result<()> {
    let staging = match args {
        ["--imports"] => return imports::run(),
        ["--do-profile"] => return profile_objects("do-profile", None),
        ["--do-storage", n, y] => {
            let students: u64 = n.parse()?;
            let years: u64 = y.parse()?;
            ensure!(
                (30..=10000).contains(&students) && (1..=10).contains(&years),
                "Invalid storage cohort"
            );
            return profile_objects(&format!("do-storage-{students}-{years}"), Some(students));
        }
        ["--staging"] => true,
        ["--reuse-build"] | [] => false,
        _ => {
            bail!(
                "Expected --staging, --do-profile, --do-storage STUDENTS YEARS, --imports or --reuse-build"
            )
        }
    };
    let n = if staging {
        10
    } else {
        env::var("API_SAMPLES").unwrap_or("100".into()).parse()?
    };
    ensure!((4..=1000).contains(&n), "Invalid API_SAMPLES");
    let client = agent();
    let _worker;
    let mut store = if staging {
        let value = load(env::var("EDAYA_BENCH_STAGING_FILE")?)?["rust"].take();
        validate_store(&value)?;
        value
    } else {
        if args.is_empty() {
            build("fixtures")?;
        }
        let ready;
        (_worker, ready) = worker::launch("benchmark", 14982, true)?;
        local_actors(&client, &ready)?
    };
    let sizes = env::var("SCHOOL_SIZES").unwrap_or("30,300".into());
    let rows = measure(&client, &mut store, staging, n, &sizes)?;
    let file = if staging {
        ".local/bench/staging.json"
    } else {
        ".local/bench/api.json"
    };
    save(file, &json!({"staging":staging,"blocks":rows}))?;
    ensure!(
        rows.iter().all(|r| r["errors"] == 0),
        "Some samples failed, see {file}"
    );
    Ok(())
}

pub(super) fn measure(
    client: &ureq::Agent,
    store: &mut V,
    staging: bool,
    n: usize,
    sizes: &str,
) -> Result<Vec<V>> {
    let cases = load("testing/benchmarks/workloads.json")?;
    let suite: Vec<_> = array(&cases)?
        .iter()
        .filter(|t| !staging || read_only(t["path"].as_str().unwrap()))
        .collect();
    let mut rows = vec![];
    let mut renewed = Instant::now();
    for t in &suite {
        if !staging && renewed.elapsed() > Duration::from_secs(120) {
            refresh(client, store)?;
            renewed = Instant::now();
        }
        let name = strval(&t["name"])?;
        sample(client, store, t, 1).with_context(|| format!("Preflight failed for {name}"))?;
        rows.push(block(client, store, &[t], n, 1, name));
    }
    if !staging {
        let find = |name: &str| {
            suite
                .iter()
                .copied()
                .find(|t| t["name"] == name)
                .expect("Missing workload")
        };
        let mix = [
            "Students",
            "Teachers",
            "Guardians",
            "Student search",
            "Assignments",
            "Roster",
            "Children",
            "Permissions",
        ]
        .map(find);
        for c in [1, 10, 50, 100] {
            refresh(client, store)?;
            rows.push(block(client, store, &mix, 80.max(2 * c), c, "Mixed reads"));
        }
        let mut total = 30;
        let mut timer = Instant::now();
        for size in sizes.split(',') {
            let size: usize = size.parse()?;
            ensure!((total..=10000).contains(&size), "Invalid SCHOOL_SIZES");
            while total < size {
                if timer.elapsed().as_secs() > 120 {
                    refresh(client, store)?;
                    timer = Instant::now();
                }
                let register = json!({
                    "name": "Register student", "role": "staff",
                    "path": "/core/commands/register-student",
                    "body": {
                        "requestId": format!("perf-register-{total}"), "schoolId": SCHOOL,
                        "firstName": "Synthetic", "lastName": format!("Student{total:05}"),
                    }
                });
                sample(client, store, &register, total)?;
                total += 1;
            }
            ensure!(
                sample(client, store, mix[0], 0)?.2["total"] == size,
                "Directory size mismatch"
            );
            rows.push(block(
                client,
                store,
                &[mix[0], mix[3]],
                40,
                1,
                &format!("Directory at {size} students"),
            ));
        }
    }
    Ok(rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurement_and_scope() {
        assert_eq!(percentile(&[], 95), None);
        assert_eq!(percentile(&[1., 2., 3., 4.], 50), Some(2.));
        assert_eq!(percentile(&[1., 2., 3., 4.], 95), Some(4.));
        assert!(!read_only("/auth/edaya/session"));
        assert!(!read_only("/core/commands/update-teacher-self-profile"));
        assert!(!read_only("/core/directory/../commands/register-student"));
        assert!(read_only("/core/queries/get-school-overview"));
        assert!(!valid("Students", &json!({"rows":[],"total":30}), &V::Null));
    }
}
