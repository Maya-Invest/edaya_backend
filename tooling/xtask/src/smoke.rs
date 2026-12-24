use super::*;
use ring::hmac;
use worker::Bridge;

fn totp(secret: &str) -> Result<String> {
    let key = data_encoding::BASE32_NOPAD.decode(secret.as_bytes())?;
    let step = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs()
        / 30;
    let tag = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &key),
        &step.to_be_bytes(),
    );
    let bytes = tag.as_ref();
    let offset = (bytes[19] & 15) as usize;
    Ok(format!(
        "{:06}",
        (u32::from_be_bytes(bytes[offset..offset + 4].try_into()?) & 0x7fff_ffff) % 1_000_000
    ))
}
struct Suite {
    bridge: Bridge,
    base: String,
    origin: String,
    web: String,
    client: ureq::Agent,
}
struct Reply {
    data: V,
    cookie: String,
}
impl Reply {
    fn cookie_pair(&self) -> &str {
        self.cookie.split(';').next().unwrap()
    }
    fn cookie(&self) -> V {
        json!({"cookie":self.cookie_pair()})
    }
}
fn bearer(token: &V) -> V {
    json!({"authorization":format!("Bearer {}",token.as_str().expect("session token")),"x-edaya-client":"native"})
}
impl Suite {
    fn http(&self, path: &str, body: V, headers: V, code: u16) -> Result<Reply> {
        let method = if body.is_null() { "GET" } else { "POST" };
        let origin = headers["origin"].as_str().unwrap_or(&self.web);
        let mut req = self
            .client
            .request(method, &format!("{}{path}", self.base))
            .set("origin", origin)
            .set("content-type", "application/json");
        if let Some(h) = headers.as_object() {
            for (k, v) in h {
                req = req.set(k, strval(v)?)
            }
        }
        let res = response(if body.is_null() {
            req.call()
        } else {
            req.send_json(body)
        })?;
        ensure!(
            res.status() == code,
            "{path} expected HTTP {code}, got {}",
            res.status()
        );
        if code == 200 {
            ensure!(
                res.header("access-control-allow-origin") == Some(origin),
                "CORS mismatch on {path}"
            )
        }
        let cookie = res.header("set-cookie").unwrap_or_default().to_string();
        let data = res
            .into_json()
            .with_context(|| format!("Expected JSON from {path}"))?;
        Ok(Reply { cookie, data })
    }
    fn auth(&self, action: &str, body: V, headers: &V, code: u16) -> Result<Reply> {
        self.http(
            &format!("/auth/edaya/{action}"),
            body,
            headers.clone(),
            code,
        )
    }
    fn rpc(&mut self, op: &str, key: &str, body: V) -> Result<V> {
        self.bridge.send(&json!({"op":op,"key":key,"body":body}))
    }
    fn identity(&mut self, action: &str, body: V) -> Result<V> {
        let mut res = self.rpc(
            "ACCOUNTS",
            "v1/{\"account\":\"fixture-runner\"}",
            json!({"action":action,"body":body,"ip":"127.0.0.1"}),
        )?;
        ensure!(
            res["status"] == 200 && !res["data"]["ok"].is_null(),
            "Identity {action} failed"
        );
        Ok(res["data"]["ok"].take())
    }
    fn otp(&mut self, email: &str) -> Result<V> {
        let row = self.identity(
            "otp/start",
            json!({"kind":"email","value":email,"requestId":uuid::Uuid::new_v4().to_string()}),
        )?;
        Ok(json!({"challenge":row["delivery"]["challenge"],"code":row["delivery"]["code"]}))
    }
    fn register(&mut self, email: &str, terms: &V, native: bool) -> Result<Reply> {
        let proof = self.otp(email)?;
        let offer = self.auth("otp/verify", proof.clone(), &V::Null, 200)?.data;
        ensure!(
            offer["state"] == "registration_required",
            "Expected registration"
        );
        let headers = if native {
            json!({"x-edaya-client":"native"})
        } else {
            V::Null
        };
        let session = self.auth(
            "registration/complete",
            json!({"challenge":proof["challenge"],"proof":offer["proof"],"termsAcceptance":terms}),
            &headers,
            200,
        )?;
        ensure!(
            session.data["state"] == "complete" && session.data["token"].is_string() == native,
            "Wrong session kind"
        );
        Ok(session)
    }
    fn phone(&mut self, to: &str) -> Result<V> {
        let mut codes = self.rpc("delivery", to, V::Null)?["codes"].take();
        ensure!(
            codes[0].is_string() && codes[0] == codes[1] && strval(&codes[0])?.len() == 6,
            "Delivery mismatch"
        );
        Ok(codes[0].take())
    }
    fn access(&self, headers: &V) -> Result<V> {
        let data = self
            .auth(
                "access-token",
                json!({"resource":self.origin}),
                headers,
                200,
            )?
            .data;
        let payload = strval(&data["accessToken"])?
            .split('.')
            .nth(1)
            .context("Malformed access token")?;
        let claims: V = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload)?)?;
        ensure!(
            claims["iss"] == self.origin && claims["aud"] == self.origin,
            "Wrong issuer or audience"
        );
        let mut auth = bearer(&data["accessToken"]);
        auth.as_object_mut().unwrap().remove("x-edaya-client");
        Ok(auth)
    }
    fn demo_timetable(&self, headers: &V) -> Result<()> {
        let mut command = json!({"academicYearId":"2025-ci",
            "startDate":"2026-09-14","endDate":"2027-07-09",
            "options":{"enforceWorkloadFulfillment":false}});
        let mut previous = None;
        for action in ["generate", "regenerate"] {
            let start = std::time::Instant::now();
            let school = self
                .http(
                    "/core/commands/generate-school-timetable",
                    command.clone(),
                    headers.clone(),
                    200,
                )?
                .data;
            let groups = array(&school["classGroups"])?;
            let count: usize = groups
                .iter()
                .filter_map(|g| g["sessions"].as_array())
                .map(Vec::len)
                .sum();
            ensure!(
                groups.len() == 5 && count > 1000 && school.get("revision").is_none(),
                "Expected a full school timetable"
            );
            let first_id = strval(&groups[0]["sessions"][0]["id"])?;
            if let Some((size, id)) = previous {
                ensure!(
                    size == count && first_id != id,
                    "School regeneration did not replace the full plan"
                );
            }
            previous = Some((count, first_id.to_owned()));
            println!(
                "Time to {action} {count} sessions was {:?}",
                start.elapsed()
            );
        }
        command["classGroupId"] = json!("ci-6a");
        command["startDate"] = json!("2027-03-01");
        command["endDate"] = json!("2027-03-05");
        let class = self
            .http(
                "/core/commands/generate-class-group-timetable",
                command.clone(),
                headers.clone(),
                200,
            )?
            .data;
        let sessions = array(&class["sessions"])?;
        ensure!(
            !sessions.is_empty() && sessions.len() == array(&class["placements"])?.len(),
            "Expected a class timetable"
        );
        let days = json!({
            "classGroupId": command["classGroupId"],
            "startDate": command["startDate"],
            "endDate": command["endDate"]
        });
        let read = self
            .http(
                "/core/queries/get-class-group-timetable",
                days,
                headers.clone(),
                200,
            )?
            .data;
        let events = array(&read["events"])?;
        ensure!(
            sessions
                .iter()
                .all(|s| events.iter().any(|e| e["lessonSessionId"] == s["id"])),
            "Generated sessions missing from timetable"
        );
        self.http("/timetable/commit", json!({}), headers.clone(), 404)?;
        Ok(())
    }

    fn demo_imports(&self, headers: &V) -> Result<()> {
        let call = |action: &str, input| -> Result<V> {
            Ok(self
                .http(
                    &format!("/core/imports/{action}"),
                    input,
                    headers.clone(),
                    200,
                )?
                .data)
        };
        let batch = call("create", json!({"academicYearId":"2025-ci"}))?;
        let id = json!({"batchId":batch["id"]});
        let csv =
            "identifier;first_name;last_name\r\nSAMPLE001;Anna;Kouamé\r\nSAMPLE002;Noé;Traoré";
        let upload = json!({"batchId":batch["id"],"fileName":"students.csv","type":"students",
            "base64":STANDARD.encode(csv)});
        let file = call("submit", upload.clone())?;
        ensure!(
            call("submit", upload)?["id"] == file["id"],
            "Import replay changed the file revision"
        );
        let review = call("validate", id.clone())?;
        let status = call("status", id.clone())?;
        ensure!(
            review["counts"]["pending"] == 2
                && status["counts"] == review["counts"]
                && status["version"] == 2
                && status.get("rows").is_none(),
            "Unexpected import progress"
        );
        let report = call(
            "report",
            json!({"batchId":batch["id"],"fileId":file["fileId"],"format":"xlsx"}),
        )?;
        let revision = call(
            "submit",
            json!({"batchId":batch["id"],"fileId":file["fileId"],
            "fileName":"corrections.xlsx","type":"students","base64":report["base64"]}),
        )?;
        ensure!(
            revision["revision"] == 2
                && call("detail", id.clone())?["rows"]
                    .as_array()
                    .is_some_and(|v| v.len() == 2),
            "Reimporting the workbook duplicated student rows"
        );
        ensure!(
            call("cancel", id)?["state"] == "cancelled",
            "Import was not cancelled"
        );
        Ok(())
    }

    fn demo(&mut self, terms: &V) -> Result<()> {
        let accounts = json!({"staff":"head@example.test","teacher":"teacher@example.test","guardian":"family@example.test"});
        let mut command = seed::command("seed", &accounts)?;
        self.http("/demo", json!({"action":"seed"}), V::Null, 404)?;
        let mut changed = command.clone();
        changed["dataset"] = json!(format!("{} ", strval(&command["dataset"])?));
        ensure!(
            self.rpc("demo", "", changed)?["status"] == 409,
            "Accepted changed recipe"
        );
        ensure!(
            self.rpc("demo", "", command.clone())?["data"]["code"] == "demo_account_missing",
            "Expected missing accounts"
        );
        let mut users = vec![];
        for role in ["staff", "teacher", "guardian"] {
            let r = self.register(strval(&accounts[role])?, terms, role != "staff")?;
            let session = if role == "staff" {
                r.cookie()
            } else {
                bearer(&r.data["token"])
            };
            let auth = self.access(&session)?;
            ensure!(
                self.http("/core/authorization/profiles", V::Null, auth.clone(), 200)?
                    .data["profiles"]
                    == json!([]),
                "Unexpected profile before seeding"
            );
            users.push(auth);
        }
        for action in ["verify", "reset"] {
            command["action"] = json!(action);
            ensure!(
                self.rpc("demo", "", command.clone())?["data"]["code"] == "demo_not_seeded",
                "Unseeded {action} did not fail"
            );
        }
        let mut original = V::Null;
        for action in ["seed", "seed", "verify"] {
            command["action"] = json!(action);
            let data = self.rpc("demo", "", command.clone())?["data"].take();
            let schools = &data["schools"];
            ensure!(
                data["portraits"] == 30
                    && schools[0]["students"] == 30
                    && schools[0]["reports"] == 30
                    && schools[0]["assessments"] == 35,
                "Invalid school recipe"
            );
            if original.is_null() {
                original = schools.clone()
            } else {
                ensure!(&original == schools, "Non-idempotent {action}")
            }
        }
        command["action"] = json!("seed");
        command["emails"].as_array_mut().unwrap().reverse();
        ensure!(
            self.rpc("demo", "", command.clone())?["data"]["code"] == "demo_mapping_changed",
            "Changed mapping accepted"
        );
        command["emails"].as_array_mut().unwrap().reverse();
        let recipe: V = serde_json::from_str(strval(&command["dataset"])?)?;
        let key = format!(
            "rust/v2/schools/{}",
            strval(&recipe["schools"][0]["history"]["studentPhotos"][0]["storageKey"])?
        );
        let old_key = key.replacen("rust/v2/", "rust/", 1);
        self.rpc("put", &old_key, json!("v1 photo"))?;
        for pass in 0..2 {
            for (i, (kind, id, path)) in [
                ("staff", "ci-st8", "/core/directory/students"),
                (
                    "teacher",
                    "ci-t1",
                    "/core/queries/get-teacher-assignment-catalog",
                ),
                ("guardian", "ci-g1", "/core/guardian/child-choices"),
            ]
            .iter()
            .enumerate()
            {
                let mut h = users[i].clone();
                let profiles = self
                    .http("/core/authorization/profiles", V::Null, h.clone(), 200)?
                    .data["profiles"]
                    .take();
                ensure!(
                    array(&profiles)?.len() == if i == 0 { 2 } else { 1 }
                        && array(&profiles)?.iter().all(|p| p["kind"] == *kind),
                    "Wrong {kind} profiles"
                );
                h["x-actor-kind"] = json!(kind);
                h["x-actor-id"] = json!(id);
                h["x-school-id"] = json!("sch-edaya-ci-cocody");
                h["x-academic-year-id"] = json!("2025-ci");
                if *kind == "guardian" {
                    let inbox = self
                        .http("/core/inbox/deliveries?limit=1", V::Null, h.clone(), 200)?
                        .data;
                    ensure!(
                        array(&inbox["items"])?.len() <= 1
                            && inbox["unreadCount"].is_u64()
                            && matches!(inbox.get("nextCursor"), Some(V::Null | V::String(_))),
                        "Incorrect guardian inbox page"
                    );
                    let conversations = self
                        .http(
                            "/core/queries/list-conversations",
                            json!({"limit":1}),
                            h.clone(),
                            200,
                        )?
                        .data;
                    let unread = self
                        .http("/core/inbox/unread-conversations", V::Null, h.clone(), 200)?
                        .data;
                    ensure!(
                        array(&conversations["items"])?.len() <= 1
                            && unread["count"].is_u64()
                            && unread["count"] == conversations["unreadCount"],
                        "Guardian conversation count disagrees with the list"
                    );
                }
                let body = if i == 1 {
                    json!({"academicYearId":"2025-ci"})
                } else {
                    V::Null
                };
                let data = self.http(path, body, h.clone(), 200)?.data;
                ensure!(
                    match i {
                        0 => data["total"] == 30,
                        1 => !array(&data["assignments"])?.is_empty(),
                        _ => array(&data["children"])?.len() == 2,
                    },
                    "Incorrect {kind} data"
                );
                if *kind == "staff" {
                    if pass == 0 {
                        self.demo_imports(&h)?;
                        self.demo_timetable(&h)?;
                    }
                    let templates = self
                        .http(
                            "/core/queries/list-document-templates",
                            json!({}),
                            h.clone(),
                            200,
                        )?
                        .data;
                    ensure!(
                        array(&templates)?
                            .iter()
                            .any(|t| t["templateKey"] == "schooling-certificate.v1"),
                        "Missing schooling certificate template"
                    );
                    let overview = self
                        .http(
                            "/core/queries/get-school-overview",
                            json!({
                                "schoolId": h["x-school-id"],
                                "academicYearId": h["x-academic-year-id"],
                                "referenceDate": "2026-01-06"
                            }),
                            h,
                            200,
                        )?
                        .data;
                    ensure!(
                        overview["kpis"]["studentCount"] == data["total"]
                            && overview["classRiskRows"].is_array(),
                        "School overview disagrees with the student directory"
                    );
                } else if *kind == "guardian" {
                    let student = strval(&data["children"][0]["id"])?;
                    let papers = self.http(
                        &format!("/core/guardian/child/papers?studentId={student}&academicYearId=2025-ci"),
                        V::Null,h.clone(),200,
                    )?.data;
                    ensure!(
                        papers["studentId"] == student
                            && papers["academicYearId"] == "2025-ci"
                            && array(&papers["items"])?.len() <= 30
                            && matches!(papers.get("nextCursor"), Some(V::Null | V::String(_))),
                        "Incorrect family paper page"
                    );
                    let home = self
                        .http(
                            "/core/queries/get-guardian-home",
                            json!({
                                "studentId": data["children"][0]["id"],
                                "academicYearId": h["x-academic-year-id"],
                                "day": "2026-01-06"
                            }),
                            h,
                            200,
                        )?
                        .data;
                    ensure!(
                        home["highlights"]["cards"]["unread"].is_u64() && home["events"].is_array(),
                        "Guardian home is missing its cards or timetable"
                    );
                }
            }
            if pass == 0 {
                self.rpc("delete", &key, V::Null)?;
                command["action"] = json!("verify");
                ensure!(
                    self.rpc("demo", "", command.clone())?["data"]["code"]
                        == "demo_portrait_missing"
                        && self.rpc("size", &key, V::Null)?["size"].is_null(),
                    "Missing portrait handling"
                );
                for action in ["reset", "verify"] {
                    command["action"] = json!(action);
                    ensure!(
                        self.rpc("demo", "", command.clone())?["data"]["schools"] == original,
                        "Reset check failed"
                    );
                }
            }
        }
        command["emails"].as_array_mut().unwrap().swap(1, 2);
        for action in ["reset", "verify"] {
            command["action"] = json!(action);
            ensure!(
                self.rpc("demo", "", command.clone())?["status"] == 200,
                "Remap failed"
            )
        }
        for (i, role) in [(1, "guardian"), (2, "teacher")] {
            ensure!(
                self.http(
                    "/core/authorization/profiles",
                    V::Null,
                    users[i].clone(),
                    200
                )?
                .data["profiles"][0]["kind"]
                    == role,
                "Remap failed"
            )
        }
        ensure!(
            self.rpc("size", &old_key, V::Null)?["size"] == 8,
            "Demo reset modified the original staging photo"
        );
        ensure!(
            self.rpc("size", "legacy/unchanged", V::Null)?["size"] == 20,
            "Unrelated object changed"
        );
        Ok(())
    }
}
pub fn run_smoke(target: &str) -> Result<()> {
    release::verify(target)?;
    let config = load(".release/wrangler.json")?;
    smoke(target, &config)?;
    // Rehearse opening the very same package on loopback. Keep
    // the packaged flags, manifest and deployed settings untouched.
    if config["vars"]["PAUSE_API"] == "true" {
        let mut opened = config.clone();
        opened["vars"]["PAUSE_API"] = json!("false");
        smoke(target, &opened)?;
    }
    Ok(())
}

fn smoke(target: &str, config: &V) -> Result<()> {
    let origin = strval(&config["vars"]["EDAYA_PUBLIC_ORIGIN"])?.to_owned();
    let web = strval(&config["vars"]["WEBAPP_ORIGIN"])?.to_owned();
    let staging = target == "staging";
    let key = random::<32>();
    let mut bindings = config["vars"].clone();
    bindings["EDAYA_SIGNING_KEY"] = json!(seed::signing_key()?);
    for name in [
        "BETTER_AUTH_SECRET",
        "EDAYA_INVITATION_SECRET",
        "EDAYA_FILE_SECRET",
    ] {
        bindings[name] = json!(secret())
    }
    let version = strval(&bindings["ACCOUNT_SECURITY_KEY_VERSION"])?;
    bindings["ACCOUNT_SECURITY_KEYS"] = json!(json!({(version):STANDARD.encode(key)}).to_string());
    let email = "admin@example.test";
    let mut terms = json!({});
    for lang in ["en", "fr"] {
        terms[lang] = json!(format!(
            r#"<html lang="{lang}"><main class="legal"><h1>Terms</h1><h2>Section</h2><p>Example agreement</p></main></html>"#
        ))
    }
    bindings["WHATSAPP_PHONE_NUMBER_ID"] = json!("0000");
    bindings["WHATSAPP_BUSINESS_ACCOUNT_ID"] = json!("1111");
    bindings["WHATSAPP_APP_SECRET"] = json!(secret());
    bindings["WHATSAPP_WEBHOOK_VERIFY_TOKEN"] = json!("synthetic-token");
    bindings["WHATSAPP_ACCESS_TOKEN"] = json!("synthetic-only");
    bindings["PLATFORM_BOOTSTRAP_EMAILS"] = json!(email);
    let mut bridge = Bridge::start("release")?;
    let wasm = fs::read_dir(".release/modules")?
        .filter_map(|e| e.ok())
        .find(|e| e.path().extension().is_some_and(|x| x == "wasm"))
        .context("Missing Wasm")?
        .file_name();
    let info=bridge.send(&json!({"config":config,"wasm":wasm.to_str(),"bindings":bindings,"staging":staging,"terms":terms}))?;
    let base = strval(&info["local"])?.to_owned();
    ensure!(
        base.strip_prefix("http://127.0.0.1:")
            .and_then(|p| p.parse::<u16>().ok())
            .is_some(),
        "Loopback required"
    );
    let mut s = Suite {
        base,
        client: agent(),
        bridge,
        origin,
        web,
    };
    let none = V::Null;
    let empty = json!({});
    ensure!(
        s.http("/reference", V::Null, V::Null, 200)?.data["service"] == "EDaya API",
        "Unexpected API"
    );
    {
        let methods = s.auth("methods", V::Null, &none, 200)?.data;
        ensure!(
            array(&methods["methods"])?
                .iter()
                .any(|m| m["key"] == "email_otp"),
            "No email OTP"
        );
        ensure!(
            s.http("/.well-known/jwks.json", V::Null, V::Null, 200)?
                .data["keys"][0]["alg"]
                == "ES256",
            "Wrong JWKS"
        );
        let preflight = s
            .client
            .request("OPTIONS", &format!("{}/auth/edaya/session", s.base))
            .set("origin", &s.web)
            .call()?;
        ensure!(
            preflight.status() == 204
                && preflight.header("access-control-allow-origin") == Some(&s.web),
            "Invalid preflight"
        );
        let paused = config["vars"]["PAUSE_API"] == "true";
        let callback = format!("{}/auth/edaya/whatsapp/webhook", s.base);
        let challenge = response(
            s.client
                .get(&callback)
                .query("hub.mode", "subscribe")
                .query("hub.verify_token", "synthetic-token")
                .query("hub.challenge", "12345")
                .call(),
        )?;
        ensure!(
            if paused {
                challenge.status() == 503
            } else {
                challenge.status() == 200 && challenge.into_string()? == "12345"
            },
            "Wrong webhook challenge or maintenance behavior"
        );
        let unsigned = response(s.client.post(&callback).send_json(json!({})))?;
        ensure!(
            unsigned.status() == if paused { 503 } else { 403 },
            "Unsigned webhook admitted"
        );
        if paused {
            s.auth("session", empty.clone(), &none, 503)?;
            s.auth("otp/start", empty.clone(), &none, 503)?;
            s.http("/core/authorization/profiles", V::Null, V::Null, 503)?;
            s.http("/core/commands/register-student", empty, V::Null, 503)?;
            if staging {
                ensure!(
                    s.rpc("demo", "", json!({"action":"reset"}))?["status"] == 403,
                    "Paused seed binding admitted maintenance"
                );
            }
            println!("Paused {target} discovery and admission checks passed");
            return Ok(());
        }
        for origin in strval(&config["vars"]["EDAYA_ORIGINS"])?.split(',') {
            s.http("/reference", V::Null, json!({"origin":origin}), 200)?;
        }
        s.http("/core/authorization/profiles", V::Null, V::Null, 401)?;
        s.auth("testing/otp", empty.clone(), &none, 404)?;
        s.http("/demo", json!({"action":"seed"}), V::Null, 404)?;
    }
    if staging {
        let discovery = s.http(
            "/auth/edaya/social/providers?application=guardian",
            V::Null,
            V::Null,
            200,
        )?;
        ensure!(
            discovery.data["providers"] == json!([]),
            "Unexpected staging social providers"
        );
        s.auth(
            "session",
            empty.clone(),
            &json!({"origin":"https://staging.app.spark.edayaplus.com"}),
            403,
        )?;
    }
    s.auth("inspect", json!({"email":email}), &none, 404)?;
    s.auth("maintenance", empty.clone(), &none, 404)?;
    s.auth(
        "session",
        empty.clone(),
        &json!({"origin":"https://untrusted.example"}),
        403,
    )?;
    ensure!(
        s.auth("methods", V::Null, &none, 200)?.data["methods"][1]["defaultChannel"] == "whatsapp",
        "Wrong phone channel"
    );
    let terms = s.auth("terms", V::Null, &none, 200)?.data;
    ensure!(
        terms["enforced"] == true
            && terms["document"]["sections"][0]["paragraphs"][0] == "Example agreement",
        "Terms unavailable"
    );
    let terms = json!({"locale":"fr","version":terms["document"]["version"],"accepted":true});
    let mut phone = json!({"kind":"phone","value":"+2250100000012","requestId":uuid::Uuid::new_v4().to_string()});
    s.auth("otp/start", phone.clone(), &none, 400)?;
    phone["termsAcceptance"] = terms.clone();
    let mut sms = phone.clone();
    sms["channel"] = json!("sms");
    s.auth("otp/start", sms, &none, 400)?;
    let started = s.auth("otp/start", phone, &none, 200)?.data;
    ensure!(started["actions"]["sms"] == false, "SMS offered");
    let code = s.phone("2250100000012")?;
    let user = s.auth(
        "otp/verify",
        json!({"challenge":started["challenge"],"code":code}),
        &none,
        200,
    )?;
    ensure!(
        user.data["state"] == "complete" && user.data["user"]["phone"] == "+2250100000012",
        "Phone verification failed"
    );
    if !staging {
        s.access(&user.cookie())?;
        println!("Production open sign-in and SMS refusal passed");
        return Ok(());
    }
    s.rpc("put", "legacy/unchanged", json!("other staging worker"))?;
    let admin_origin = "https://staging.admin.edayaplus.com";
    let mut admin_browser = user.cookie();
    admin_browser["origin"] = json!(admin_origin);
    s.auth("session", empty.clone(), &admin_browser, 401)?;
    s.auth(
        "access-token",
        json!({"resource":s.origin}),
        &admin_browser,
        401,
    )?;
    let proof = s.otp(email)?;
    ensure!(
        s.auth(
            "otp/status",
            json!({"challenge":proof["challenge"]}),
            &none,
            200
        )?
        .data["lifecycle"]
            == "pending",
        "OTP status mismatch"
    );
    let offer = s
        .auth("otp/verify", proof.clone(), &admin_browser, 200)?
        .data;
    ensure!(
        offer["state"] == "registration_required",
        "Expected first registration"
    );
    s.auth("otp/verify", proof.clone(), &none, 400)?;
    let enrolled = s.auth(
        "registration/complete",
        json!({"challenge":proof["challenge"],"proof":offer["proof"],"termsAcceptance":terms}),
        &admin_browser,
        200,
    )?;
    ensure!(
        enrolled.data["user"]["emailVerified"] == true,
        "Unverified operator"
    );
    let mut admin_browser = enrolled.cookie();
    admin_browser["origin"] = json!(admin_origin);
    let mfa = s
        .auth("totp/enroll", empty.clone(), &admin_browser, 200)?
        .data;
    admin_browser["x-edaya-client"] = json!("native");
    let login = s.auth(
        "totp/confirm",
        json!({"challenge":mfa["challenge"],"code":totp(strval(&mfa["secret"])?)?}),
        &admin_browser,
        200,
    )?;
    ensure!(
        login.data["account"]["id"] == enrolled.data["account"]["id"]
            && login.data["account"].get("security").is_none(),
        "Incorrect account after enrollment"
    );
    ensure!(
        login.cookie.starts_with("__Host-edaya_session_")
            && login.cookie.contains("HttpOnly; SameSite=Lax;")
            && login.cookie.contains("Secure"),
        "Cookie settings mismatch"
    );
    let renewal = bearer(&login.data["token"]);
    s.auth("session", empty.clone(), &login.cookie(), 401)?;
    let legacy = format!("__Host-edaya_session={}", strval(&login.data["token"])?);
    for origin in [s.web.as_str(), admin_origin] {
        s.auth(
            "session",
            empty.clone(),
            &json!({"origin":origin,"cookie":legacy}),
            401,
        )?;
    }
    let jar = format!("{}; {}", user.cookie_pair(), login.cookie_pair());
    let web_cookie = json!({"cookie":jar});
    let cookie = json!({"origin":admin_origin,"cookie":jar});
    ensure!(
        s.auth("session", empty.clone(), &web_cookie, 200)?.data["user"] == user.data["user"]
            && s.auth("session", empty.clone(), &cookie, 200)?.data["user"]["email"] == email,
        "One browser must resolve the correct account for each app"
    );
    s.access(&web_cookie)?;
    s.access(&cookie)?;
    let cleared = s.auth("sign-out", empty.clone(), &web_cookie, 200)?;
    ensure!(
        cleared.cookie.split_once('=').map(|p| p.0) == user.cookie.split_once('=').map(|p| p.0)
            && cleared.cookie.contains("Max-Age=0"),
        "WebApp sign-out cleared the wrong cookie"
    );
    s.auth("session", empty.clone(), &web_cookie, 401)?;
    ensure!(
        s.auth("session", empty.clone(), &cookie, 200)?.data["user"]["email"] == email
            && s.auth("security", empty.clone(), &renewal, 200)?.data["totpEnabled"] == true,
        "Enrolled session"
    );
    s.auth(
        "notification-language/select",
        json!({"locale":"en"}),
        &renewal,
        200,
    )?;
    ensure!(
        s.auth("notification-language", empty.clone(), &renewal, 200)?
            .data["locale"]
            == "en",
        "Locale mismatch"
    );
    s.auth(
        "notification-language/select",
        json!({"locale":"fr"}),
        &renewal,
        200,
    )?;
    s.auth(
        "access-token",
        json!({"resource":"https://staging.api-rs.edayaplus.com"}),
        &renewal,
        400,
    )?;
    let mut admin = s.access(&renewal)?;
    admin["x-actor-kind"] = json!("platform");
    ensure!(
        s.http("/.well-known/jwks.json", V::Null, V::Null, 200)?
            .data["keys"][0]["alg"]
            == "ES256",
        "Wrong JWKS"
    );
    ensure!(
        s.http("/core/platform/me", V::Null, admin.clone(), 200)?
            .data["email"]
            == email,
        "Wrong admin"
    );
    ensure!(
        s.http("/core/authorization/profiles", V::Null, admin.clone(), 200)?
            .data["profiles"]
            == json!([]),
        "Unexpected profiles"
    );
    let issue = json!({"requestId":uuid::Uuid::new_v4().to_string(),"email":"owner@example.test","locale":"en"});
    let issue_response = s
        .http(
            "/core/platform/creation-invitations/issue",
            issue.clone(),
            admin.clone(),
            200,
        )?
        .data;
    let mail = s.rpc(
        "PLATFORM",
        r#"v1/"platform""#,
        json!({
            "method": "POST", "path": "internal-mail-claim",
            "principal": {"subject": "administration-mail", "assurance": "verified"},
            "body": null,
        }),
    )?;
    let token = json!({"token":mail["data"]["message"]["token"]});
    let review = "/public/invitation-claims/verify";
    let complete = "/public/invitation-claims/complete";
    let mismatch = s.http(review, token.clone(), cookie.clone(), 200)?.data;
    ensure!(
        mismatch["action"] == "switch_account",
        "Wrong account accepted"
    );
    s.http(
        complete,
        json!({"claim":mismatch["claim"],"requestId":uuid::Uuid::new_v4().to_string()}),
        cookie.clone(),
        403,
    )?;
    let fresh = s.http(review, token, V::Null, 200)?.data;
    ensure!(fresh["action"] == "register", "Expected registration");
    let invited = s.http(
        complete,
        json!({"claim":fresh["claim"],"requestId":uuid::Uuid::new_v4().to_string(),"termsAcceptance":terms}),
        json!({"x-edaya-client":"native"}),
        200,
    )?;
    let accepted = &invited.data;
    ensure!(
        accepted["state"] == "accepted"
            && accepted["kind"] == "school-creation"
            && s.auth("session", empty.clone(), &invited.cookie(), 200)?
                .data["user"]["email"]
                == issue["email"]
            && s.auth("session", empty.clone(), &bearer(&accepted["token"]), 200)?
                .data["user"]["email"]
                == issue["email"],
        "Wrong invitation owner"
    );
    let mut school = load("testing/application/fixtures/provision.json")?;
    school["creationInvitationId"] = issue_response["id"].clone();
    let owner = s.access(&bearer(&accepted["token"]))?;
    for replay in [false, true] {
        let response = s.http(
            "/core/onboarding/provision",
            school.clone(),
            owner.clone(),
            200,
        )?;
        ensure!(
            response.data["yearId"].is_string()
                && response.data["replayed"].as_bool().unwrap_or(false) == replay,
            "School registration replay mismatch"
        );
    }
    ensure!(
        !array(
            &s.http("/core/authorization/profiles", V::Null, owner, 200)?
                .data["profiles"]
        )?
        .is_empty(),
        "Missing owner profile"
    );
    s.auth("sign-out-all", empty.clone(), &cookie, 200)?;
    s.auth("session", empty.clone(), &renewal, 401)?;
    s.http("/core/platform/me", V::Null, admin, 401)?;
    let browser = s.register("guardian@example.test", &terms, false)?;
    s.http("/core/platform/me", V::Null, renewal, 401)?;
    let setup = s
        .auth("totp/enroll", empty.clone(), &browser.cookie(), 200)?
        .data;
    let confirm = s.auth(
        "totp/confirm",
        json!({"challenge":setup["challenge"],"code":totp(strval(&setup["secret"])?)?}),
        &browser.cookie(),
        200,
    )?;
    ensure!(
        array(&confirm.data["recoveryCodes"])?.len() == 10,
        "Wrong recovery codes"
    );
    s.auth("session", empty.clone(), &browser.cookie(), 401)?;
    let strong = confirm.cookie();
    let additional = s
        .auth(
            "identifiers/start",
            json!({
                "kind": "phone", "value": "+2250500000012",
                "requestId": uuid::Uuid::new_v4().to_string(), "recoveryEligible": true,
            }),
            &strong,
            200,
        )?
        .data;
    let code = s.phone("2250500000012")?;
    let linked = s
        .auth(
            "otp/verify",
            json!({"challenge":additional["challenge"],"code":code}),
            &strong,
            200,
        )?
        .data;
    let identifier = array(&linked["account"]["identifiers"])?
        .iter()
        .find(|i| i["kind"] == "phone")
        .context("Not linked")?;
    s.auth(
        "identifiers/messaging-primary",
        json!({"identifierId":identifier["id"]}),
        &strong,
        200,
    )?;
    s.auth("totp/disable", empty.clone(), &strong, 200)?;
    s.auth("session", empty, &strong, 401)?;
    s.demo(&terms)?;
    println!("Staging smoke passed");
    Ok(())
}
