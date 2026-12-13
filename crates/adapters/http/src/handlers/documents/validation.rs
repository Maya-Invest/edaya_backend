use base64::Engine;
use edaya_school::domain::Result;
use edaya_school::domain::documents::files::{Attachment, conflict};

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
        return Err(conflict(
            "ATTACHMENT_CONTENT_INVALID",
            "Uploaded content does not match the admitted type",
        ));
    }
    Ok(super::sha(data))
}

pub fn data_uri(mime: &str, bytes: &[u8]) -> String {
    let mut uri = format!("data:{mime};base64,");
    base64::engine::general_purpose::STANDARD.encode_string(bytes, &mut uri);
    uri
}
