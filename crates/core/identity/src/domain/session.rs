//! Session validity depends only on the stored records and the supplied clock.
use super::{INVALID, REAUTH, Result};
use serde_json::Value;

const RECENT_LOGIN_MS: i64 = 5 * 60 * 1_000;

pub(crate) fn validate(session: &Value, account: &Value, now: i64, recent: bool) -> Result<()> {
    if session["version"] != account["securityVersion"]
        || session["expiresAt"].as_i64().ok_or(INVALID)? <= now
        || (recent
            && (session["teacherScope"].is_object()
                || now - session["primaryAt"].as_i64().ok_or(INVALID)? > RECENT_LOGIN_MS))
    {
        return Err(REAUTH);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn expiry_and_account_revocation_invalidate_a_session() {
        let session = json!({"version": 2, "expiresAt": 100});
        let account = json!({"securityVersion": 2});
        assert_eq!(validate(&session, &account, 99, false), Ok(()));
        assert_eq!(validate(&session, &account, 100, false), Err(REAUTH));
        let revoked = json!({"securityVersion": 3});
        assert_eq!(validate(&session, &revoked, 99, false), Err(REAUTH));
    }

    #[test]
    fn malformed_timestamps_preserve_the_invalid_request_error() {
        let account = json!({"securityVersion": 2});
        let mut session = json!({"version": 2});
        assert_eq!(validate(&session, &account, 1, false), Err(INVALID));
        session["expiresAt"] = json!(100);
        assert_eq!(validate(&session, &account, 1, true), Err(INVALID));
        assert_eq!(validate(&session, &account, 1, false), Ok(()));
    }

    #[test]
    fn recent_login_is_inclusive_and_excludes_teacher_credentials() {
        let account = json!({"securityVersion": 2});
        let mut session = json!({"version": 2, "expiresAt": 400_000, "primaryAt": 0});
        assert_eq!(validate(&session, &account, 300_000, true), Ok(()));
        assert_eq!(validate(&session, &account, 300_001, true), Err(REAUTH));
        session["teacherScope"] = json!({});
        assert_eq!(validate(&session, &account, 1, true), Err(REAUTH));
        assert_eq!(validate(&session, &account, 1, false), Ok(()));
    }
}
