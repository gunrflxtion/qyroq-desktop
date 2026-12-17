use super::Provider;
use crate::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use std::{io::Read, path::Path, sync::Arc};

pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_IMAGES: usize = 4;
pub const MAX_TEXT_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct ImageInput {
    mime: &'static str,
    encoded: Arc<str>,
    len: usize,
}

impl ImageInput {
    #[cfg(unix)]
    pub(crate) fn screenshot(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_IMAGE_BYTES || mime_type(bytes) != Some("image/png") {
            return Err("Invalid or oversized window PNG".into());
        }
        Ok(Self {
            mime: "image/png",
            encoded: STANDARD.encode(bytes).into(),
            len: bytes.len(),
        })
    }

    pub fn byte_len(&self) -> usize {
        self.len
    }
}

pub enum Attachment {
    Document(crate::attachments::Document),
    Text(String),
    Image(ImageInput),
}

fn mime_type(header: &[u8]) -> Option<&'static str> {
    if header.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if header.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if header.starts_with(b"RIFF") && header.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

pub fn read_attachment(path: &Path, image_budget: usize) -> Result<Attachment> {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(crate::OPEN_FLAGS)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err("Attachment must be a regular file.".into());
    }

    let mut bytes = Vec::new();
    Read::by_ref(&mut file).take(12).read_to_end(&mut bytes)?;
    let mime = mime_type(&bytes);
    let zip = bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06");
    if mime.is_none() && (zip || file.metadata()?.len() > MAX_TEXT_BYTES as u64) {
        return Ok(Attachment::Document(crate::attachments::Document::new(
            file, zip,
        )?));
    }
    let limit = if mime.is_some() {
        image_budget.min(MAX_IMAGE_BYTES)
    } else {
        MAX_TEXT_BYTES
    };
    if bytes.len() <= limit {
        file.take((limit + 1 - bytes.len()) as u64)
            .read_to_end(&mut bytes)?;
    }
    if bytes.len() > limit {
        return Err(if mime.is_some() {
            "Images must total at most 4 MiB per message."
        } else {
            "File changed during attachment. Select it again."
        }
        .into());
    }
    match mime {
        Some(mime) => Ok(Attachment::Image(ImageInput {
            mime,
            encoded: Arc::from(STANDARD.encode(&bytes)),
            len: bytes.len(),
        })),
        None => Ok(Attachment::Text(
            String::from_utf8(bytes).map_err(|_| "Use a PNG, JPEG, WebP or UTF-8 text file.")?,
        )),
    }
}

pub(super) fn apply(
    provider: Provider,
    payload: &mut Value,
    index: usize,
    images: &[ImageInput],
) -> Result<()> {
    if images.is_empty() {
        return Ok(());
    }
    let message = match provider {
        Provider::OpenAi | Provider::Ollama => &mut payload["messages"][index + 1],
        Provider::Anthropic => &mut payload["messages"][index],
        Provider::Gemini => &mut payload["contents"][index],
        Provider::Demo => return Err("Demo does not support image attachments.".into()),
    };
    if provider == Provider::Ollama {
        message["images"] = Value::Array(
            images
                .iter()
                .map(|img| json!(img.encoded.as_ref()))
                .collect(),
        );
        return Ok(());
    }
    let key = if provider == Provider::Gemini {
        "parts"
    } else {
        "content"
    };
    let mut parts = if provider == Provider::Gemini {
        message[key]
            .as_array()
            .cloned()
            .ok_or("Invalid Gemini message")?
    } else {
        vec![json!({"type": "text", "text": message[key].as_str().ok_or("Invalid image message")?})]
    };
    parts.extend(images.iter().map(|image| match provider {
        Provider::OpenAi => json!({"type":"image_url", "image_url":{
            "url": format!("data:{};base64,{}", image.mime, image.encoded)
        }}),
        Provider::Anthropic => json!({"type":"image", "source":{
            "type":"base64", "media_type":image.mime, "data":image.encoded.as_ref()
        }}),
        Provider::Gemini => json!({"inlineData":{
            "mimeType":image.mime, "data":image.encoded.as_ref()
        }}),
        _ => unreachable!("Provider handled above"),
    }));
    message[key] = Value::Array(parts);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_targets_the_selected_user_message_across_providers() {
        let image = ImageInput {
            mime: "image/png",
            encoded: Arc::from("aW1hZ2U="),
            len: 5,
        };
        for (provider, mut payload, expected_pointer, expected_value) in [
            (
                Provider::OpenAi,
                json!({"messages":[{"role":"system"},{"content":"old"},{"content":"look"},{"content":"tool result"}]}),
                "/messages/2/content/1/image_url/url",
                "data:image/png;base64,aW1hZ2U=",
            ),
            (
                Provider::Ollama,
                json!({"messages":[{"role":"system"},{"content":"old"},{"content":"look"}]}),
                "/messages/2/images/0",
                "aW1hZ2U=",
            ),
            (
                Provider::Anthropic,
                json!({"messages":[{"content":"old"},{"content":"look"}]}),
                "/messages/1/content/1/source/media_type",
                "image/png",
            ),
            (
                Provider::Gemini,
                json!({"contents":[{"parts":[{"text":"old"}]},{"parts":[{"text":"look"}]}]}),
                "/contents/1/parts/1/inlineData/mimeType",
                "image/png",
            ),
        ] {
            apply(provider, &mut payload, 1, std::slice::from_ref(&image)).unwrap();
            assert_eq!(
                payload.pointer(expected_pointer),
                Some(&json!(expected_value))
            );
        }
    }
}
