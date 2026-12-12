use super::*;
pub fn path(path: &str) -> Option<&str> {
    path.strip_prefix("/core/teachers/")?
        .strip_suffix("/quick-login-code")
        .filter(|s| !s.is_empty() && !s.contains('/'))
}
pub fn request(
    method: &str,
    raw: &str,
    input: Value,
) -> Result<(ActorId, Option<edaya_domain::quick_code::Issue>)> {
    let id = ActorId::new(
        &percent_decode_str(raw)
            .decode_utf8()
            .map_err(|_| Error::Invalid("Invalid teacher identifier"))?,
    )?;
    let issue = match method {
        "GET" => None,
        "POST" => {
            let q: edaya_domain::quick_code::Issue = body(input)?;
            if !platform::uuid_format(&q.request_id) {
                return Err(Error::Invalid("Invalid request identifier"));
            }
            Some(q)
        }
        _ => return Err(Error::Missing),
    };
    Ok((id, issue))
}
