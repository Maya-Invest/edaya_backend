//! File operations run outside the owner's database transaction.
use edaya_school::domain::{Error, Result, documents::files::Attachment};
pub trait BlobStorage {
    async fn read(&self, file: &Attachment) -> Result<Vec<u8>>;
    async fn write(&self, key: &str, mime: &str, body: Vec<u8>) -> Result<()>;
    async fn delete(&self, key: &str) -> Result<()>;
}

pub trait AttachmentCopy {
    fn storage(&self) -> &impl BlobStorage;
    type Error: From<Error>;
    type Output;
    async fn reserve(&mut self, id: &str, checksum: &str) -> Result<()>;
    async fn attach(&mut self, checksum: String) -> std::result::Result<Self::Output, Self::Error>;
}

pub async fn copy<C: AttachmentCopy>(
    host: &mut C,
    a: &Attachment,
) -> std::result::Result<C::Output, C::Error> {
    let bytes = host.storage().read(a).await?;
    let checksum = validate(a, &bytes)?;
    let file = a.accept(&checksum)?;
    host.reserve(&a.id, &checksum).await?;
    host.storage()
        .write(&file.storage_key, &file.mime_type, bytes)
        .await?;
    let result = host.attach(checksum).await?;
    // The original remains eligible for durable cleanup if this attempt fails.
    let _ = host.storage().delete(&a.storage_key).await;
    Ok(result)
}

use crate::jobs::JobOutcome;
use edaya_kernel::Instant;

/// A claim excludes writers. A crash before acknowledgement leaves it eligible
/// for another idempotent deletion.
pub trait Disposal {
    type Error;
    fn due(&self) -> std::result::Result<Option<(String, Instant)>, Self::Error>;
    async fn reserve(&self, key: &str) -> std::result::Result<bool, Self::Error>;
    async fn delete(&self, key: &str) -> std::result::Result<(), Self::Error>;
    async fn finish(&self, key: String) -> std::result::Result<bool, Self::Error>;
}
pub async fn cleanup<D: Disposal>(
    host: &D,
    now: impl Fn() -> Instant,
) -> std::result::Result<JobOutcome, D::Error> {
    for _ in 0..8 {
        let Some((key, at)) = host.due()? else {
            return Ok(JobOutcome::Complete);
        };
        if at > now() {
            return Ok(JobOutcome::ResumeAt(at));
        }
        if !host.reserve(&key).await? {
            continue;
        }
        host.delete(&key).await?;
        if !host.finish(key).await? {
            return Ok(JobOutcome::RetryAt(
                Instant::from_timestamp_millis(now().timestamp_millis() + 60000)
                    .unwrap_or_else(&now),
            ));
        }
    }
    Ok(JobOutcome::Continue)
}

pub fn validate(a: &Attachment, data: &[u8]) -> Result<String> {
    let valid = match a.mime_type.as_str() {
        "image/png" => {
            data.starts_with(b"\x89PNG\r\n\x1a\n")
                && (a.purpose != "teacher.signature" || valid_signature(data))
        }
        "image/jpeg" => data.starts_with(&[255, 216, 255]),
        "image/webp" => data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP"),
        _ => false,
    };
    if !valid {
        return Err(edaya_school::domain::documents::files::conflict(
            "ATTACHMENT_CONTENT_INVALID",
            "Uploaded content does not match the admitted type",
        ));
    }
    Ok(crate::checksum(data))
}

fn valid_signature(data: &[u8]) -> bool {
    if data.len() < 33 || data[12..16] != *b"IHDR" || data[24] != 8 || data[28] != 0 {
        return false;
    }
    for offset in [16, 20] {
        let n = u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap());
        if !(1..=1024).contains(&n) {
            return false;
        }
    }
    let mut buf = &data[8..];
    while buf.len() >= 12 {
        let n = u32::from_be_bytes(buf[..4].try_into().unwrap()) as usize;
        if n > buf.len() - 12 || &buf[4..8] == b"acTL" {
            return false;
        }
        if &buf[4..8] == b"IEND" {
            if n != 0 || buf.len() != 12 {
                return false;
            }
            break;
        }
        buf = &buf[n + 12..]
    }
    let mut decoder =
        png::Decoder::new_with_limits(std::io::Cursor::new(data), png::Limits { bytes: 8_388_608 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let Ok(mut reader) = decoder.read_info() else {
        return false;
    };
    let Some(size) = reader.output_buffer_size().filter(|v| *v <= 4_194_304) else {
        return false;
    };
    reader.next_frame(&mut vec![0; size]).is_ok() && reader.finish().is_ok()
}
