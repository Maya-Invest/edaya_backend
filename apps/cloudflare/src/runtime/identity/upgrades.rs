//! A native client can discover an available replacement before sign-in.
//! Reported metadata is untrusted and must never decide access to an account.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rule {
    enabled: bool,
    minimum: i32,
    verified_available_build: i32,
}

pub(super) fn minimum(env: &Env, req: &Request) -> Option<i32> {
    if req.method() != Method::Get || req.path() != "/auth/edaya/methods" {
        return None;
    }
    let edaya_http::MobileBuild {
        app,
        platform,
        build,
    } = edaya_http::mobile_build(|key| header(req, key))?;
    let raw = env.secret("EDAYA_MOBILE_UPGRADES").ok()?.to_string();
    let policy: Value = serde_json::from_str(&raw).ok()?;
    let rule: Rule = serde_json::from_value(policy.get(&app)?.get(&platform)?.clone()).ok()?;
    (rule.enabled && rule.verified_available_build >= rule.minimum && build < rule.minimum)
        .then_some(rule.minimum)
}
