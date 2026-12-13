use super::{Effect, string, uploads};
use crate::request::body;
use edaya_school::{
    domain::{Error, Instant, Result},
    ports::documents::Documents,
    services::{
        Session,
        documents::{self as docs, files as app},
    },
};
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::Value;

pub(crate) enum Transfer<'a> {
    Grant,
    Bundle,
    Reserve,
    Bytes(&'a str),
    Download(&'a str),
    Portraits,
    Copy,
    Upload(uploads::Upload),
}

pub(super) fn parse<'a>(method: &'a str, path: &'a str) -> Option<Transfer<'a>> {
    use Transfer::*;
    Some(match (method, path) {
        (_, "internal-file-reserve") => Reserve,
        (_, "internal-file-copy") => Copy,
        (_, "internal-file-transfer") => Bytes(method),
        ("GET", path) => Download(path.strip_prefix("/core/files/")?),
        ("POST", "/core/queries/grant-document-download") => Grant,
        ("POST", "/core/queries/grant-document-bundle-download") => Bundle,
        ("POST", "/core/queries/get-student-portrait-grants") => Portraits,
        ("POST", path) => Upload(uploads::parse(path)?),
        _ => return None,
    })
}

impl Transfer<'_> {
    pub(super) fn handle(
        self,
        repo: &impl Documents,
        s: &Session,
        input: Value,
        max: u32,
        now: Instant,
    ) -> Result<Effect> {
        match self {
            Self::Grant => Ok(Effect::Papers(
                vec![docs::download(repo, s, string(&input, "id")?)?],
                false,
            )),
            Self::Bundle => {
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Bundle {
                    issuance_ids: Vec<String>,
                }
                let q: Bundle = body(input)?;
                Ok(Effect::Papers(
                    docs::bundle(repo, s, &q.issuance_ids)?,
                    true,
                ))
            }
            Self::Reserve => {
                app::reserve_copy(
                    repo,
                    s,
                    string(&input, "id")?,
                    string(&input, "checksum")?,
                    now,
                )?;
                Ok(Effect::Done(Value::Null))
            }
            Self::Bytes(method) => {
                let id = string(&input, "id")?;
                let file = match method {
                    "GET" => docs::file(repo, s, id)?,
                    "PUT" => app::pending(repo, s, id, now)?,
                    _ => return Err(Error::Forbidden),
                };
                if input["key"] != file.storage_key {
                    return Err(Error::Forbidden);
                }
                Ok(Effect::Bytes(file))
            }
            Self::Download(path) => {
                let (id, action) = path.split_once('/').ok_or(Error::Missing)?;
                if !matches!(action, "download-url" | "content") {
                    return Err(Error::Missing);
                }
                let id = percent_decode_str(id)
                    .decode_utf8()
                    .map_err(|_| Error::Missing)?;
                Ok(Effect::Download(docs::file(repo, s, &id)?))
            }
            Self::Portraits => Ok(Effect::Portraits(app::grants(repo, s, body(input)?)?)),
            Self::Copy => {
                let (path, q, hash): (String, Value, String) = body(input)?;
                uploads::parse(&path).ok_or(Error::Missing)?.handle(
                    repo,
                    s,
                    q,
                    Some(hash),
                    max,
                    now,
                )
            }
            Self::Upload(upload) => upload.handle(repo, s, input, None, max, now),
        }
    }
}
