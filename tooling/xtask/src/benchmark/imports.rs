//! Time real HTTP requests and Durable Object alarms on a fresh local school per size.
use super::*;
use std::collections::HashSet;

pub(super) fn run() -> Result<()> {
    build("fixtures")?;
    let mut results = Vec::new();
    for size in [1000, 5000, 10000] {
        let sample = measure(size).with_context(|| format!("Import {size} students"))?;
        println!("{sample}");
        results.push(sample);
        save(".local/bench/imports.json", &json!(results))?;
    }
    Ok(())
}

fn measure(size: usize) -> Result<V> {
    let (_worker, ready) = worker::launch("benchmark-imports", 14982, true)?;
    let client = agent();
    let actors = local_actors(&client, &ready)?;
    let staff = &actors["staff"];
    let base = strval(&staff["base"])?;
    ensure!(local_base(base), "Imports require a local fixture");
    let post = |path: &str, body: V| -> Result<V> {
        let result = response(
            client
                .post(&format!("{base}/core/{path}"))
                .set(
                    "authorization",
                    &format!("Bearer {}", strval(&staff["accessToken"])?),
                )
                .set("x-school-id", SCHOOL)
                .set("x-actor-kind", "staff")
                .set("x-actor-id", strval(&staff["actorId"])?)
                .set("x-academic-year-id", strval(&staff["year"])?)
                .send_json(body),
        )?;
        ensure!(result.status() == 200, "{path}: HTTP {}", result.status());
        let mut bytes = Vec::new();
        result.into_reader().read_to_end(&mut bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    let count = || -> Result<u64> {
        post("queries/get-app-shell-counts", json!({"schoolId": SCHOOL}))?["studentCount"]
            .as_u64()
            .context("Missing school count")
    };
    let initial = count()?;
    // Match the corrected walkthrough. Keep placements fixed to fit the demo classes.
    let classes = ["6ème 2", "5ème 1", "4ème 1", "3ème 1"];
    let split = size * 3 / 5;
    let files = [0..split, split..size].map(|range| {
        let mut csv =
            String::from("first_name;last_name;identifier;class_name;enrollment_effective_date\n");
        for i in range {
            let placement = if i < 960 && i % 20 == 1 {
                format!("{};2026-09-15", classes[i / 20 % 4])
            } else {
                ";".into()
            };
            csv.push_str(&format!("Aya;Touré;BENCH-{i:05};{placement}\n"));
        }
        STANDARD.encode(csv)
    });
    let start = Instant::now();
    let batch = post("imports/create", json!({"academicYearId":staff["year"]}))?;
    let id = strval(&batch["id"])?;
    for (i, file) in files.iter().enumerate() {
        post(
            "imports/submit",
            json!({"batchId":id,"type":"students","fileName":format!("students-{i}.csv"),"base64":file}),
        )?;
    }
    let uploaded = Instant::now();
    let selector = json!({"batchId":id});
    let preview = post("imports/validate", selector.clone())?;
    ensure!(
        preview["counts"] == json!({"pending":size}),
        "Unexpected validation counts: {}",
        preview["counts"]
    );
    let approval = json!({"batchId":id,"revision":preview["batch"]["revision"],"previewDigest":preview["batch"]["previewDigest"]});
    drop(preview);
    let validated = Instant::now();
    let running = post("imports/confirm", approval)?;
    let confirmed = Instant::now();
    let mut polls = vec![];
    let completed = loop {
        ensure!(
            confirmed.elapsed() < Duration::from_secs(180),
            "Import timed out"
        );
        std::thread::sleep(Duration::from_secs(3));
        let requested = Instant::now();
        let status = post("imports/status", selector.clone())?;
        polls.push(requested.elapsed().as_millis());
        match strval(&status["batch"]["state"])? {
            "running" => (),
            "completed" => break status,
            state => bail!("Unexpected import state: {state}"),
        }
    };
    let observed = Instant::now();
    let timestamp = |batch: &V| -> Result<_> {
        Ok(chrono::DateTime::parse_from_rfc3339(strval(
            &batch["updatedAt"],
        )?)?)
    };
    let elapsed = timestamp(&completed["batch"])? - timestamp(&running)?;
    let detail = post("imports/detail", selector)?;
    let finished = Instant::now();
    let rows = array(&detail["rows"])?;
    let targets: HashSet<_> = rows
        .iter()
        .map(|r| strval(&r["targetId"]))
        .collect::<Result<_>>()?;
    ensure!(
        completed["counts"]
            == json!({"created":size, "studentsRegistered":size,"studentsEnrolled":48})
            && detail["counts"] == completed["counts"]
            && rows.len() == size
            && rows.iter().all(|r| r["outcome"] == "created")
            && targets.len() == size
            && !targets.contains("")
            && count()? == initial + size as u64,
        "Incorrect import results: {}",
        completed["counts"]
    );
    Ok(json!({
        "students":size,"enrolled":48,"createAndSubmitMs":(uploaded-start).as_millis(),
        "validateMs":(validated-uploaded).as_millis(),"confirmMs":(confirmed-validated).as_millis(),
        "serverConfirmToCompleteMs":elapsed.num_milliseconds(),"pollMs":polls,
        "observedAfterConfirmMs":(observed-confirmed).as_millis(),
        "finalDetailMs":(finished-observed).as_millis(),"totalMs":(finished-start).as_millis()
    }))
}
