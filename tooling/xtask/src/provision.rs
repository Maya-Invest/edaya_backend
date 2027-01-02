//! Offline reconciliation. Never contact Cloudflare or accept private values.
//! A missing observation is different from a verified absent resource.
use super::*;

const ORDER: [&str; 4] = ["FILES", "DLQ", "NOTIFICATION_JOBS", "WORKER"];
const CHECKS: [&str; 11] = [
    "account",
    "privateStorage",
    "queueOwnership",
    "namespaces",
    "isolatedCredentials",
    "browser",
    "emailSender",
    "whatsappTemplates",
    "pushProject",
    "callbacks",
    "operator",
];

fn resources(target: &str, cfg: &V) -> Result<V> {
    let worker = strval(&cfg["name"])?;
    let bucket_owner = if target == "staging" {
        "shared-staging"
    } else {
        worker
    };
    let queue = &cfg["queues"]["consumers"][0];
    let mut classes = Vec::new();
    for migration in array(&cfg["migrations"])? {
        classes.extend(array(&migration["new_sqlite_classes"])?);
    }
    Ok(json!({
        "FILES":{"name":cfg["r2_buckets"][0]["bucket_name"], "owner":bucket_owner},
        "DLQ":{"name":queue["dead_letter_queue"], "owner":worker},
        "NOTIFICATION_JOBS":{"name":queue["queue"], "owner":worker},
        "WORKER":{"name":worker,"owner":target,"namespaces":classes}
    }))
}

pub fn plan(target: &str) -> Result<()> {
    let cfg = release::config(target)?;
    let vars = &cfg["vars"];
    let api = strval(&vars["EDAYA_PUBLIC_ORIGIN"])?;
    let web = strval(&vars["WEBAPP_ORIGIN"])?;
    let templates: V = serde_json::from_str(strval(&vars["WHATSAPP_BUSINESS_TEMPLATES"])?)?;
    let events: Vec<_> = templates
        .as_object()
        .context("Missing business templates")?
        .keys()
        .collect();
    let desired = json!({
        "environment":target, "worker":cfg["name"], "resources":resources(target,&cfg)?,
        "order":ORDER, "policy":if target=="staging" {"retain"} else {"create only verified absent resources"},
        "bindings":cfg["durable_objects"]["bindings"], "queues":cfg["queues"], "schedule":cfg["triggers"],
        "paused":{"api":vars["PAUSE_API"],"jobs":vars["PAUSE_JOBS"],"scheduler":vars["PAUSE_SCHEDULER"]},
        "credentialNames":seed::KEYS, "conditionalCredentials":seed::SOCIAL, "requiredChecks":CHECKS,
        "bootstrap":"One private PLATFORM_BOOTSTRAP_EMAILS address on an empty directory only. Remove after verified sign-in.",
        "providers":{"browser":cfg["browser"]["binding"], "email":cfg["send_email"][0]["name"],
            "whatsapp":["otp","invitation","business"],"businessTemplates":events,"push":"FCM","sms":false},
        "publicOrigin":api,"issuer":vars["EDAYA_ISSUER"],"audience":vars["EDAYA_AUDIENCE"],
        "browserOrigins":strval(&vars["EDAYA_ORIGINS"])?.split(',').collect::<Vec<_>>(),
        "invitationLanding":format!("{web}/invite/"), "whatsappLanding":format!("{web}/account_linking/"),
        "whatsappWebhook":format!("{api}/auth/edaya/whatsapp/webhook"),
        "appleReturn":format!("{api}/auth/edaya/social/callback/apple"),
        "routeChange":false,
        "holds":["verify canonical and alternate routes",if target=="staging" {"keep social sign-in disabled and Spark offline"} else {"verify social binding states and Spark callers"},"verify WhatsApp webhook registration","verify provider receipt and recipient controls","obtain separate live approval"]
    });
    println!("{}", serde_json::to_string_pretty(&desired)?);
    Ok(())
}

fn reconcile(target: &str, cfg: &V, inventory: &V) -> Result<V> {
    ensure!(
        inventory["environment"] == target && inventory["worker"] == cfg["name"],
        "Wrong environment or Worker"
    );
    for check in CHECKS {
        ensure!(
            inventory["verified"][check] == true,
            "Unverified input {check}"
        );
    }
    let expected = resources(target, cfg)?;
    let mut create = vec![];
    for name in ORDER {
        let observed = &inventory["resources"][name];
        if observed == "absent"
            && target == "production"
            && inventory["resources"]["WORKER"] == "absent"
        {
            create.push(name);
        } else {
            ensure!(
                *observed == expected[name],
                "Missing or conflicting {name} ownership or bindings"
            );
        }
    }
    let mut credentials = json!({});
    for name in seed::KEYS {
        if name == "PLATFORM_BOOTSTRAP_EMAILS"
            && !create.contains(&"WORKER")
            && inventory["credentials"].get(name).is_none()
        {
            continue;
        }
        ensure!(
            inventory["credentials"][name] == target,
            "Missing or wrong environment for {name}"
        );
        credentials[name] = json!(target);
    }
    for name in seed::SOCIAL {
        let state = &inventory["credentials"][name];
        ensure!(
            state == "disabled" || state == target,
            "Missing or wrong environment for {name}"
        );
        ensure!(
            target != "staging" || state == "disabled",
            "Staging cutover requires OTP only"
        );
        credentials[name] = state.clone();
    }
    ensure!(
        credentials["EDAYA_APPLE_CLIENT_SECRETS"] == "disabled"
            || credentials["EDAYA_SOCIAL_CLIENTS"] == target,
        "Apple sign-in requires social clients"
    );
    let verified = CHECKS
        .into_iter()
        .map(|key| (key.to_string(), json!(true)))
        .collect::<serde_json::Map<_, _>>();
    // Construct the redacted result from known fields, never echo user input.
    Ok(json!({"dryRun":true,"routeChange":false,"create":create,
        "after":{"fixture":true,"environment":target,"worker":cfg["name"],"verified":verified,
        "credentials":credentials,"resources":expected}}))
}

pub fn preview(target: &str, path: &str) -> Result<()> {
    let cfg = release::config(target)?;
    ensure!(
        cfg["vars"]["PAUSE_API"] == "true",
        "Provisioning requires a paused package"
    );
    let result = reconcile(target, &cfg, &load(path)?)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

// This is the environment reviewer's attestation about the current live
// deployment. The new package's phase alone cannot establish its predecessor.
fn transition(target: &str, cfg: &V, commit: &str, phase: &str, prior: &V) -> Result<()> {
    let expected = match phase {
        "paused" => return Ok(()),
        "api" => "paused",
        "active" => "api",
        _ => bail!("Unknown release phase"),
    };
    ensure!(
        prior["environment"] == target
            && prior["worker"] == cfg["name"]
            && prior["sourceCommit"] == commit
            && prior["phase"] == expected
            && prior["canonicalOrigin"] == cfg["vars"]["EDAYA_PUBLIC_ORIGIN"]
            && prior["verified"] == true,
        "Missing verified {expected} deployment on the canonical route for this revision"
    );
    ensure!(
        phase != "active" || prior["authenticated"] == true,
        "Missing authenticated API verification"
    );
    Ok(())
}

// Bind a reviewed (non-fixture) ownership inventory to this exact upload.
// A new Worker may be absent only after the private bucket and queues exist.
pub fn deployment(
    target: &str,
    cfg: &V,
    manifest: &str,
    initial: bool,
    commit: &str,
    phase: &str,
) -> Result<Vec<&'static str>> {
    let inventory: V = serde_json::from_str(&env::var("EDAYA_RELEASE_INVENTORY")?)?;
    ensure!(
        inventory["fixture"] == false
            && inventory["manifest"] == manifest
            && inventory["accountHash"] == hash(env::var("CLOUDFLARE_ACCOUNT_ID")?),
        "Unverified release inventory"
    );
    transition(target, cfg, commit, phase, &inventory["predecessor"])?;
    let result = reconcile(target, cfg, &inventory)?;
    let required = if initial {
        json!(["WORKER"])
    } else {
        json!([])
    };
    ensure!(
        result["create"] == required,
        "Resource setup incomplete or unsafe credential overwrite"
    );
    Ok(seed::SOCIAL
        .into_iter()
        .filter(|name| inventory["credentials"][*name] == target)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_requires_the_verified_previous_phase_on_this_route_and_revision() -> Result<()> {
        let cfg: V = serde_json::from_str(include_str!(
            "../../../apps/cloudflare/wrangler.staging.jsonc"
        ))?;
        let check = |phase, evidence: &V| transition("staging", &cfg, "candidate", phase, evidence);
        check("paused", &V::Null)?;
        let mut evidence = json!({
            "environment":"staging","worker":"edaya-staging-api","sourceCommit":"candidate",
            "phase":"paused","canonicalOrigin":"https://staging.api.edayaplus.com",
            "verified":true
        });
        check("api", &evidence)?;
        assert!(check("active", &evidence).is_err());
        evidence["phase"] = json!("api");
        assert!(check("active", &evidence).is_err());
        evidence["authenticated"] = json!(true);
        check("active", &evidence)?;
        for phase in ["api", "active"] {
            assert!(check(phase, &V::Null).is_err());
            evidence["phase"] = json!(if phase == "api" { "paused" } else { "api" });
            for (field, wrong) in [
                ("environment", json!("production")),
                ("worker", json!("legacy")),
                ("sourceCommit", json!("previous")),
                ("verified", json!(false)),
                ("canonicalOrigin", json!("https://api.edayaplus.com")),
                ("phase", json!("active")),
            ] {
                let mut other = evidence.clone();
                other[field] = wrong;
                assert!(check(phase, &other).is_err(), "{field}");
            }
        }
        Ok(())
    }
}
