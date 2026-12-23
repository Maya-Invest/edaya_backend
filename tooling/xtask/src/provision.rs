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
        "credentialNames":seed::KEYS, "requiredChecks":CHECKS,
        "bootstrap":"One private PLATFORM_BOOTSTRAP_EMAILS address on an empty directory only. Remove after verified sign-in.",
        "providers":{"browser":cfg["browser"]["binding"], "email":cfg["send_email"][0]["name"],
            "whatsapp":["otp","invitation","business"],"businessTemplates":events,"push":"FCM","sms":false},
        "publicOrigin":api,"issuer":vars["EDAYA_ISSUER"],"audience":vars["EDAYA_AUDIENCE"],
        "browserOrigins":strval(&vars["EDAYA_ORIGINS"])?.split(',').collect::<Vec<_>>(),
        "invitationLanding":format!("{web}/invite/"), "whatsappLanding":format!("{web}/account_linking/"),
        "appleReturn":format!("{api}/auth/edaya/social/callback/apple"),
        "routeChange":false,
        "holds":["verify canonical and alternate routes","confirm Google and Apple clients","confirm Spark callers and WhatsApp webhook destination","verify provider receipt and recipient controls","obtain separate live approval"]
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

// Bind a reviewed (non-fixture) ownership inventory to this exact upload.
// A new Worker may be absent only after the private bucket and queues exist.
pub fn deployment(target: &str, cfg: &V, manifest: &str, initial: bool) -> Result<()> {
    let inventory: V = serde_json::from_str(&env::var("EDAYA_RELEASE_INVENTORY")?)?;
    ensure!(
        inventory["fixture"] == false
            && inventory["manifest"] == manifest
            && inventory["accountHash"] == hash(env::var("CLOUDFLARE_ACCOUNT_ID")?),
        "Unverified release inventory"
    );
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
    Ok(())
}
