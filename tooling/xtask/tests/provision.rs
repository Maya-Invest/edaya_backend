use serde_json::{Value, json};
use std::{fs, process::Command};

fn preview(target: &str, inventory: &Value) -> Option<Value> {
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), inventory.to_string()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .env_remove("EDAYA_RELEASE_PHASE")
        .args(["provision", target, "--dry-run"])
        .arg(file.path())
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&output.stdout).contains("sensitive"));
    output
        .status
        .success()
        .then(|| serde_json::from_slice(&output.stdout).unwrap())
}

#[test]
fn fresh_production_can_resume_after_creating_just_the_bucket() {
    let fresh: Value = serde_json::from_str(include_str!(
        "../../../testing/backend/fixtures/provision-production.json"
    ))
    .unwrap();
    let plan = preview("production", &fresh).unwrap();
    assert_eq!(
        plan["create"],
        json!(["FILES", "DLQ", "NOTIFICATION_JOBS", "WORKER"])
    );
    assert_eq!(
        preview("production", &plan["after"]).unwrap()["create"],
        json!([])
    );
    let mut partial = fresh.clone();
    partial["resources"]["FILES"] = plan["after"]["resources"]["FILES"].clone();
    let resumed = preview("production", &partial).unwrap();
    assert_eq!(
        resumed["create"],
        json!(["DLQ", "NOTIFICATION_JOBS", "WORKER"])
    );
    assert_eq!(resumed["after"], plan["after"]);
    assert!(preview("staging", &fresh).is_none());
    for (path, wrong) in [
        ("/resources/FILES", json!("edaya-staging")),
        ("/resources/DLQ", json!("unknown")),
        ("/resources/WORKER", json!("sensitive")),
        ("/credentials/EDAYA_SIGNING_KEY", json!("staging")),
        ("/credentials/WHATSAPP_ACCESS_TOKEN", Value::Null),
        (
            "/credentials/WHATSAPP_WEBHOOK_VERIFY_TOKEN",
            json!("staging"),
        ),
        ("/credentials/WHATSAPP_APP_SECRET", Value::Null),
        ("/verified/privateStorage", json!(false)),
    ] {
        let mut bad = fresh.clone();
        *bad.pointer_mut(path).unwrap() = wrong;
        assert!(preview("production", &bad).is_none(), "{path}");
    }
}

#[test]
fn staging_is_retain_only_including_retired_namespaces() {
    let mut observed: Value = serde_json::from_str(include_str!(
        "../../../testing/backend/fixtures/provision-staging.json"
    ))
    .unwrap();
    let retained = preview("staging", &observed).unwrap();
    assert_eq!(retained["create"], json!([]));
    assert_eq!(retained["after"], observed);
    for key in ["WHATSAPP_WEBHOOK_VERIFY_TOKEN", "WHATSAPP_APP_SECRET"] {
        let mut missing = observed.clone();
        missing["credentials"].as_object_mut().unwrap().remove(key);
        assert!(preview("staging", &missing).is_none(), "{key}");
    }
    observed["resources"]["WORKER"]["namespaces"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(preview("staging", &observed).is_none());
    observed["resources"]["WORKER"] = json!("absent");
    assert!(preview("staging", &observed).is_none());
}

#[test]
fn activation_is_explicit_and_has_no_route_side_effect() {
    for (phase, api, jobs) in [
        ("paused", "true", "true"),
        ("api", "false", "true"),
        ("active", "false", "false"),
        ("typo", "", ""),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .env("EDAYA_RELEASE_PHASE", phase)
            .args(["plan", "production"])
            .output()
            .unwrap();
        if phase == "typo" {
            assert!(!output.status.success());
        } else {
            let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(plan["routeChange"], false);
            assert_eq!(
                plan["whatsappWebhook"],
                "https://api.edayaplus.com/auth/edaya/whatsapp/webhook"
            );
            assert_eq!(plan["publicOrigin"], "https://api.edayaplus.com");
            assert_eq!(
                plan["paused"],
                json!({"api":api,"scheduler":jobs,"jobs":jobs})
            );
        }
    }
}

#[test]
fn social_bindings_require_explicit_environment_or_disabled() {
    let mut inventory: Value = serde_json::from_str(include_str!(
        "../../../testing/backend/fixtures/provision-production.json"
    ))
    .unwrap();
    for name in ["EDAYA_SOCIAL_CLIENTS", "EDAYA_APPLE_CLIENT_SECRETS"] {
        for invalid in [Value::Null, json!("staging"), json!("sensitive")] {
            inventory["credentials"][name] = invalid;
            assert!(preview("production", &inventory).is_none());
        }
        inventory["credentials"][name] = json!("production");
        let after = &preview("production", &inventory).unwrap()["after"];
        assert_eq!(after["credentials"][name], "production");
        assert_eq!(preview("production", after).unwrap()["create"], json!([]));
    }
    inventory["credentials"]["EDAYA_SOCIAL_CLIENTS"] = json!("disabled");
    assert!(preview("production", &inventory).is_none());
}

#[test]
fn staging_keeps_spark_and_social_offline() {
    let mut inventory: Value = serde_json::from_str(include_str!(
        "../../../testing/backend/fixtures/provision-staging.json"
    ))
    .unwrap();
    inventory["credentials"]["EDAYA_SOCIAL_CLIENTS"] = json!("staging");
    assert!(preview("staging", &inventory).is_none());
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["plan", "staging"])
        .output()
        .unwrap();
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        plan["whatsappWebhook"],
        "https://staging.api.edayaplus.com/auth/edaya/whatsapp/webhook"
    );
    let origins = plan["browserOrigins"].as_array().unwrap();
    assert!(!origins.contains(&json!("https://staging.app.spark.edayaplus.com")));
    assert!(origins.contains(&json!("https://staging.guardian.edayaplus.com")));
    assert!(origins.contains(&json!("https://staging.teacher.edayaplus.com")));
    assert!(origins.contains(&json!("https://staging.app-dart.edayaplus.com")));
    assert!(origins.contains(&json!("https://staging.admin-dart.edayaplus.com")));
}
