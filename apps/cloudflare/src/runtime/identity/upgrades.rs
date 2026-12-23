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
    let app = header(req, "X-Edaya-App")?;
    let platform = header(req, "X-Edaya-Platform")?;
    let build = header(req, "X-Edaya-Build")?;
    if !matches!(app.as_str(), "guardian" | "teacher")
        || !matches!(platform.as_str(), "ios" | "android")
        || build.starts_with('0')
        || !build.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let build = build.parse::<i32>().ok()?;
    let raw = env.secret("EDAYA_MOBILE_UPGRADES").ok()?.to_string();
    let policy: Value = serde_json::from_str(&raw).ok()?;
    let rule: Rule = serde_json::from_value(policy.get(&app)?.get(&platform)?.clone()).ok()?;
    (rule.enabled && rule.verified_available_build >= rule.minimum && build < rule.minimum)
        .then_some(rule.minimum)
}
