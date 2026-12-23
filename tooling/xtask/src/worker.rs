use super::*;
use std::process::{Child, ChildStdout};
pub struct Bridge {
    child: Child,
    reader: BufReader<ChildStdout>,
}
impl Bridge {
    pub fn start(file: &str) -> Result<Self> {
        let mut child = Command::new("node")
            .arg(format!("{TOOLS}/{file}.mjs"))
            .env_remove("EDAYA_WORKER_SECRETS")
            .env_remove("EDAYA_STAGING_DEMO")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let reader = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, reader })
    }
    pub fn send(&mut self, data: &V) -> Result<V> {
        writeln!(self.child.stdin.as_mut().unwrap(), "{}", data)?;
        let mut line = String::new();
        loop {
            line.clear();
            ensure!(
                self.reader.read_line(&mut line)? > 0,
                "Cloudflare bridge exited early"
            );
            if line.starts_with('{') {
                return Ok(serde_json::from_str(&line)?);
            }
            eprint!("{line}");
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..100 {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub fn signup(base: &str, web: &str, email: &str, dir: &Path) -> Result<String> {
    let a = agent();
    let auth = |action: &str, data: V| -> Result<V> {
        let res = response(
            a.post(&format!("{base}/auth/edaya/{action}"))
                .set("origin", web)
                .send_json(data),
        )?;
        ensure!(
            res.status() == 200,
            "Fixture {action}: HTTP {}",
            res.status()
        );
        Ok(res.into_json()?)
    };
    let challenge = auth("otp/start", json!({"kind":"email","value":email}))?["challenge"].take();
    let entry = fs::read_to_string(dir.join("otp.jsonl"))?
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<V>(l).ok())
        .find(|r| r["challenge"] == challenge)
        .context("No OTP in fixture mailbox")?;
    let offer = auth(
        "otp/verify",
        json!({"challenge":challenge,"code":entry["code"]}),
    )?;
    let registration = auth(
        "registration/complete",
        json!({"challenge":challenge,"proof":offer["proof"]}),
    )?;
    Ok(strval(&registration["user"]["id"])?.into())
}
fn bind(v: &mut V, ids: &[String]) -> Result<()> {
    match v {
        V::Object(o) => {
            for item in o.values_mut() {
                bind(item, ids)?
            }
        }
        V::Array(a) => {
            for item in a {
                bind(item, ids)?
            }
        }
        V::String(s) if s.starts_with("$account:") => {
            *s = ids
                .get(s[9..].parse::<usize>()?)
                .context("Missing fixture subject")?
                .clone()
        }
        _ => (),
    }
    Ok(())
}
fn admin_fixture(at: std::time::SystemTime) -> Result<V> {
    // The overview only includes deliveries within the last 7 or 30 days.
    let now = chrono::DateTime::<chrono::Utc>::from(at)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let raw = include_str!("../../../testing/backend/fixtures/admin.json");
    Ok(serde_json::from_str(
        &raw.replace("\"$now\"", &serde_json::to_string(&now)?),
    )?)
}

pub fn launch(label: &str, port: u16, demo: bool) -> Result<(Bridge, V)> {
    launch_with(
        label,
        port,
        demo,
        ".local/worker",
        "apps/cloudflare/wrangler.staging.jsonc",
    )
}

pub(super) fn launch_with(
    label: &str,
    port: u16,
    demo: bool,
    build: &str,
    config: &str,
) -> Result<(Bridge, V)> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    ensure!(
        port >= 1024
            && !label.is_empty()
            && label.len() <= 80
            && label
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c)),
        "Invalid fixture label or port"
    );
    let root = Path::new(".local/app-integration");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)?;
    ensure!(
        root.canonicalize()?.starts_with(env::current_dir()?),
        "Unsafe fixture root"
    );
    let dir = tempfile::Builder::new()
        .prefix(&format!("{label}-"))
        .tempdir_in(root)?
        .keep()
        .canonicalize()?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    for (name, data) in [
        ("otp.jsonl", ""),
        ("clock", "0"),
        ("subjects.json", "[]"),
        ("requests.log", ""),
    ] {
        fs::write(dir.join(name), data)?;
    }
    let manual = label == "local-demo" && demo;
    let host = if manual { "localhost" } else { "127.0.0.1" };
    let origin = format!("http://{host}:{port}");
    let web = if manual {
        "http://localhost:5173"
    } else if label == "admin" {
        "http://127.0.0.1:14177"
    } else {
        "http://127.0.0.1:14173"
    };
    let mut allowed: Vec<_> = [14173, 14174, 14176, 14177, 4173, 5173, 5174, 8787]
        .iter()
        .flat_map(|port| ["localhost", "127.0.0.1"].map(|host| format!("http://{host}:{port}")))
        .collect();
    allowed.push(origin.clone());
    let mut bindings = load(config)?["vars"].take();
    let admin = if label == "admin" {
        "admin@edaya.test"
    } else {
        "fixture-admin@edaya.test"
    };
    let overrides = json!({
        "PAUSE_API":"false", "PAUSE_JOBS":"false", "PAUSE_SCHEDULER":"false",
        "EDAYA_PUBLIC_ORIGIN": origin,
        "API_ORIGIN": origin,
        "EDAYA_ISSUER": origin,
        "EDAYA_AUDIENCE": origin,
        "EDAYA_ORIGINS": allowed.join(","),
        "TRUSTED_ORIGINS": allowed.join(","),
        "WEBAPP_ORIGIN": web,
        "PLATFORM_BOOTSTRAP_EMAILS":admin,
        "REQUIRE_PRIVILEGED_TOTP":"false",
        "AUTH_TERMS_MODE":"off",
        "ALLOW_PUBLIC_SCHOOL_REGISTRATION":"false",
        "BETTER_AUTH_SECRET":secret(),
        "EDAYA_SIGNING_KEY":seed::signing_key()?,
        "EDAYA_FILE_SECRET":secret(),
        "EDAYA_INVITATION_SECRET":secret(),
        "ACCOUNT_SECURITY_KEYS":json!({"v1":STANDARD.encode(random::<32>())}).to_string()
    });
    bindings
        .as_object_mut()
        .unwrap()
        .extend(overrides.as_object().unwrap().clone());
    if label == "admin" {
        ensure!(!demo, "Admin requires an empty fixture");
        let data = admin_fixture(std::time::SystemTime::now())?;
        bindings["EDAYA_PLATFORM_FIXTURES"] = json!(data["platform"].to_string());
        bindings["EDAYA_FIXTURES"] = json!(data["schools"].to_string());
    }
    let mut bridge = Bridge::start("miniflare")?;
    let first = bridge.send(&json!({
        "dir":dir,"label":label,"port":port,"manual":manual,
        "bindings":bindings,"allowed":allowed,"build":build,"config":config
    }))?;
    let local = strval(&first["local"])?;
    ensure!(
        local
            .strip_prefix("http://127.0.0.1:")
            .and_then(|p| p.parse::<u16>().ok())
            .is_some(),
        "Non-local Worker"
    );
    let mut seed = json!({});
    if demo {
        let mut data = load("testing/backend/fixtures/demo.json")?;
        let ids: Vec<_> = array(&data["emails"])?
            .iter()
            .map(|e| signup(local, web, strval(e)?, &dir))
            .collect::<Result<_>>()?;
        bind(&mut data, &ids)?;
        let photos: Vec<_> = array(&data["schools"][0]["history"]["studentPhotos"])?
            .iter()
            .map(|photo| -> Result<V> {
                Ok(json!({
                    "key":format!("rust/schools/{}",strval(&photo["storageKey"])?),
                    "contentType":photo["mimeType"],
                    "bytes":data["portrait"]
                }))
            })
            .collect::<Result<_>>()?;
        seed = json!({"schools":data["schools"],"platform":data["platform"],"objects":photos});
    }
    let ready = bridge.send(&seed)?;
    ensure!(ready["ready"] == origin, "Worker did not start");
    Ok((
        bridge,
        json!({
            "ready": true, "url": origin, "directory": dir,
            "schemaFingerprint": digest(CONTRACT)?,
            "otp": dir.join("otp.jsonl"),
            "clock": dir.join("clock"),
            "policy": dir.join("subjects.json")
        }),
    ))
}
pub fn serve(mut args: &[&str]) -> Result<()> {
    let (mut port, mut label, mut demo, mut reuse) = (14986, "client", false, false);
    while !args.is_empty() {
        match args {
            ["--label", l, rest @ ..] => {
                label = l;
                args = rest
            }
            ["--port", p, rest @ ..] => {
                port = p.parse()?;
                args = rest
            }
            ["--demo", rest @ ..] => {
                demo = true;
                args = rest
            }
            ["--reuse-build", rest @ ..] => {
                reuse = true;
                args = rest
            }
            _ => bail!("Invalid serve options"),
        }
    }
    if !reuse {
        build("fixtures")?
    }
    let (mut server, ready) = launch(label, port, demo)?;
    println!("{ready}");
    std::io::stdout().flush()?;
    let _keep_alive = server.child.stdin.take();
    ensure!(server.child.wait()?.success(), "Worker failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_overview_and_school_share_the_delivery_time() -> Result<()> {
        let data = admin_fixture(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(123))?;
        let platform = &data["platform"]["deliveries"][0]["message"];
        assert_eq!(platform["sentAt"], "1970-01-01T00:02:03.000Z");
        assert_eq!(platform, &data["schools"][0]["deliveries"][0]["message"]);
        assert_eq!(
            platform["sentAt"],
            data["platform"]["schools"][0]["createdAt"]
        );
        Ok(())
    }
}
