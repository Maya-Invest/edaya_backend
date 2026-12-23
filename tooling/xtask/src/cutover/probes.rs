//! Synthetic wire checks on the local fixture Worker. Never persist credentials or headers wholesale.
use super::*;

struct Probes<'a> {
    client: &'a ureq::Agent,
    base: &'a str,
    actors: &'a V,
    results: V,
}

impl Probes<'_> {
    fn request(&self, method: &str, path: &str, role: &str) -> Result<ureq::Request> {
        let mut req = self.client.request(method, &format!("{}{path}", self.base));
        if !role.is_empty() {
            let actor = &self.actors[role];
            req = req.set(
                "Authorization",
                &format!("Bearer {}", strval(&actor["accessToken"])?),
            );
            for (header, key) in [
                ("X-School-Id", "schoolId"),
                ("X-Actor-Kind", "kind"),
                ("X-Actor-Id", "actorId"),
            ] {
                req = req.set(header, strval(&actor[key])?);
            }
        }
        Ok(req)
    }

    fn record(
        &mut self,
        key: &str,
        result: Result<ureq::Response, ureq::Error>,
    ) -> Result<(V, Option<String>)> {
        let res = response(result).with_context(|| format!("Probe {key}"))?;
        let status = res.status();
        ensure!(
            status < 500 || (status == 503 && CALLBACKS.contains(&key)),
            "Unexpected HTTP {status} for {key}"
        );
        let tag = res.header("etag").map(String::from);
        let mut headers = json!({});
        for header in [
            "cache-control",
            "content-type",
            "www-authenticate",
            "vary",
            "access-control-allow-origin",
            "access-control-allow-credentials",
            "access-control-expose-headers",
            "access-control-allow-headers",
            "access-control-allow-methods",
            "access-control-max-age",
        ] {
            if let Some(value) = res.header(header) {
                headers[header] = json!(value);
            }
        }
        let raw = res.into_string()?;
        let mut body: V = if raw.is_empty() {
            V::Null
        } else {
            serde_json::from_str(&raw).with_context(|| format!("Non-JSON body on {key}"))?
        };
        if key == "GET /.well-known/jwks.json" {
            let keys = body["keys"]
                .as_array_mut()
                .context("Missing signing keys")?;
            ensure!(!keys.is_empty(), "Empty key set");
            for jwk in keys {
                for field in ["kid", "x", "y"] {
                    ensure!(!strval(&jwk[field])?.is_empty(), "Missing {field}");
                    jwk[field] = json!("$text");
                }
            }
        }
        // Canonical JSON preserves array order and ignores object key ordering.
        let mut row = json!({"status":status,"headers":headers});
        if !raw.is_empty() {
            row["bodySha256"] = json!(hash(serde_json::to_vec(&body)?));
        }
        if let Some(code) = body.get("code").and_then(V::as_str) {
            row["code"] = json!(code);
        }
        if tag.is_some() {
            row["etag"] = json!(true);
        }
        ensure!(self.results.get(key).is_none(), "Duplicate probe {key}");
        self.results[key] = row;
        Ok((body, tag))
    }

    fn reviewed(&mut self) -> Result<()> {
        let reviews = load("contracts/operation-review.json")?;
        for group in reviews.as_object().context("Review groups")?.values() {
            for operation in array(&group["operations"])? {
                let key = strval(operation)?;
                let (method, template) = key.split_once(' ').context("Missing method")?;
                let path = template.replace("{id}", "phase0-missing");
                let role = if group["classification"] == "other-consumer" {
                    ""
                } else {
                    "staff"
                };
                let req = self.request(method, &path, role)?;
                let result = if method == "GET" {
                    req.call()
                } else {
                    let body = match template {
                        "/core/entities/class-subjects/delete" => json!({"id":"ci-cs-6a-fr"}),
                        "/core/entities/class-subjects/batch-delete" => {
                            json!({"ids":["ci-cs-6a-fr"]})
                        }
                        _ => json!({}),
                    };
                    req.send_json(body)
                };
                self.record(key, result)?;
                if group["classification"] == "expected-rejection" {
                    ensure!(
                        self.results[key]["status"] == group["status"]
                            && self.results[key]["code"] == group["code"],
                        "Changed rejection for {key}, got {}",
                        self.results[key]
                    );
                }
            }
        }
        Ok(())
    }

    fn registration(&mut self, cached: ureq::Request) -> Result<()> {
        let register = self.request("POST", "/core/commands/register-student", "staff")?;
        let mut cmd = json!({
            "id":"phase0-student", "schoolId":self.actors["staff"]["schoolId"],
            "firstName":"Synthetic", "lastName":"Cutover", "requestId":"phase0-registration",
            "createdAt":"2026-09-01T00:00:00.000Z"
        });
        let (first, _) = self.record("registration.create", register.clone().send_json(&cmd))?;
        let (replay, _) = self.record("registration.retry", register.clone().send_json(&cmd))?;
        ensure!(
            first["id"] == "phase0-student" && first == replay,
            "Registration retry changed the student"
        );
        cmd["lastName"] = json!("Different");
        self.record("registration.conflict", register.send_json(&cmd))?;
        let read = self.request("GET", "/core/entities/students/phase0-student", "staff")?;
        let (saved, _) = self.record("registration.read", read.call())?;
        ensure!(
            saved["lastName"] == first["lastName"],
            "Read after conflicting write changed"
        );
        let (page, _) = self.record("directory.after-registration", cached.call())?;
        ensure!(
            page["total"] == 31,
            "Registration failed to invalidate the directory exactly once"
        );
        Ok(())
    }

    fn edge(&mut self) -> Result<()> {
        let path = "/core/directory/students?limit=30&offset=0";
        let web = "http://127.0.0.1:14173";
        for (key, origin) in [
            ("preflight.allowed", web),
            ("preflight.denied", "https://invalid.example"),
        ] {
            let req = self
                .request("OPTIONS", path, "")?
                .set("Origin", origin)
                .set("Access-Control-Request-Method", "GET");
            self.record(key, req.call())?;
        }
        for (key, url) in [
            ("GET /reference", "/reference"),
            ("directory.anonymous", path),
            ("private.dispatch", "/dispatch"),
        ] {
            self.record(key, self.request("GET", url, "")?.set("Origin", web).call())?;
        }
        let directory = self.request("GET", path, "staff")?.set("Origin", web);
        let (page, tag) = self.record("directory.page", directory.clone().call())?;
        ensure!(page["total"] == 30, "Expected initial student directory");
        let cached = directory.set("If-None-Match", &tag.context("Missing directory ETag")?);
        self.record("directory.unchanged", cached.clone().call())?;
        ensure!(
            self.results["directory.unchanged"]["status"] == 304,
            "ETag was ignored"
        );
        self.record(
            "directory.wrong-actor",
            cached.clone().set("X-Actor-Id", "ci-st-missing").call(),
        )?;
        self.registration(cached)?;
        let roster = "/core/queries/get-attendance-roster";
        for role in ["staff", "guardian"] {
            let req = self.request("POST", roster, role)?;
            self.record(
                &format!("roster.{role}.class-only"),
                req.send_json(json!({"classGroupId":"ci-6a"})),
            )?;
        }
        self.record(
            "roster.invalid-json",
            self.request("POST", roster, "staff")?
                .set("Content-Type", "application/json")
                .send_string("{"),
        )?;
        let req = self
            .request("POST", "/auth/edaya/sign-out", "")?
            .set("X-Edaya-Client", "native")
            .set(
                "Authorization",
                &format!("Bearer {}", strval(&self.actors["staff"]["renewal"])?),
            );
        self.record("native.sign-out", req.send_json(json!({})))?;
        self.record(
            "directory.revoked-session",
            self.request("GET", path, "staff")?.call(),
        )?;
        Ok(())
    }
}

pub(super) fn capture(client: &ureq::Agent, actors: &V) -> Result<V> {
    let mut probes = Probes {
        client,
        actors,
        base: strval(&actors["staff"]["base"])?,
        results: json!({}),
    };
    probes.reviewed()?;
    probes.edge()?;
    Ok(probes.results)
}
