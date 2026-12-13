use super::{Effect, string};
use crate::{request::body, response::render};
use edaya_school::{
    domain::{
        Error, Instant, Result,
        documents::files::{Category, Completion},
    },
    ports::documents::Files,
    services::{Session, documents::files as app},
};
use serde_json::Value;

pub(crate) struct Upload {
    create: bool,
    kind: Category,
}
pub(super) fn parse(path: &str) -> Option<Upload> {
    let cmd = path.strip_prefix("/core/commands/")?;
    let (op, res) = cmd.split_once('-')?;
    let kind = match res {
        "teacher-signature-upload" => Category::Signature,
        "school-issuance-asset-upload" => Category::Asset,
        "profile-photo-upload" => Category::Photo,
        _ => return None,
    };
    match op {
        "create" => Some(Upload { create: true, kind }),
        "complete" => Some(Upload {
            create: false,
            kind,
        }),
        _ => None,
    }
}

impl Upload {
    pub(super) fn handle(
        self,
        repo: &impl Files,
        s: &Session,
        input: Value,
        verified: Option<String>,
        max: u32,
        now: Instant,
    ) -> Result<Effect> {
        let Upload { create, kind } = self;
        if create {
            if kind == Category::Signature
                && input.as_object().is_none_or(|m| {
                    m.keys().any(|k| {
                        !matches!(
                            k.as_str(),
                            "fileName" | "mimeType" | "sizeBytes" | "attachmentId"
                        )
                    })
                })
            {
                return Err(Error::Invalid("Invalid signature"));
            }
            return Ok(Effect::Upload(app::create(
                repo,
                s,
                body(input)?,
                kind,
                max,
                now,
            )?));
        }
        let value = if kind == Category::Signature {
            if input.as_object().is_none_or(|m| m.len() != 1) {
                return Err(Error::Invalid("Invalid signature"));
            }
            app::complete(
                repo,
                s,
                kind,
                string(&input, "attachmentId")?,
                None,
                verified.as_deref(),
                now,
            )?
        } else {
            let q: Completion = body(input)?;
            app::complete(repo, s, kind, &q.id, Some(&q), verified.as_deref(), now)?
        };
        match value {
            app::Finished::Copy(v) => Ok(Effect::Copy(v)),
            app::Finished::Ready(v) => Ok(Effect::Done(render(v)?)),
            app::Finished::Teacher(v) => Ok(Effect::Done(render(v)?)),
        }
    }
}
