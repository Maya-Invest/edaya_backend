#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Fault(pub u16, pub &'static str);
pub type Result<T> = std::result::Result<T, Fault>;
pub const STORAGE: Fault = Fault(503, "authentication_unavailable");
pub const REAUTH: Fault = Fault(401, "reauthentication_required");
pub(crate) const INVALID_CODE: Fault = Fault(400, "invalid_code");
pub(crate) const EXHAUSTED: Fault = Fault(429, "attempts_exhausted");
pub(crate) const INVALID: Fault = Fault(400, "invalid_request");
pub(crate) const fn bad(code: &'static str) -> Fault {
    Fault(400, code)
}

pub fn error_code(code: &str) -> Option<&'static str> {
    [
        "account_command_conflict",
        "account_disabled",
        "active_account_required",
        "attempts_exhausted",
        "authentication_unavailable",
        "authenticator_required",
        "channel_unavailable",
        "continuity_proof_required",
        "delivery_unavailable",
        "identifier_not_found",
        "identifier_unavailable",
        "invalid_code",
        "invalid_identifier",
        "invalid_invitation",
        "invalid_registration",
        "invalid_request",
        "invalid_resource",
        "invitation_account_mismatch",
        "not_found",
        "phone_country_unsupported",
        "rate_limited",
        "reauthentication_required",
        "recovery_identifier_required",
        "recovery_unavailable",
        "registration_disabled",
        "request_conflict",
        "resend_too_soon",
        "standard_sign_in_required",
        "totp_already_enabled",
        "totp_required",
    ]
    .into_iter()
    .find(|v| *v == code)
}
