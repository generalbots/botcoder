//! Attachment loading: images as base64, text files inlined.

use crate::llm::Attachment;
use std::path::Path;

pub const MAX_ATTACHMENT_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_ATTACHMENTS: usize = 4;

pub fn detect_mime(path: &str) -> &'static str {
    let extension = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "csv" => "text/csv",
        "md" | "markdown" => "text/markdown",
        "rs" => "text/rust",
        "toml" => "text/toml",
        "yaml" | "yml" => "text/yaml",
        "py" => "text/x-python",
        "js" | "mjs" => "text/javascript",
        "ts" => "text/typescript",
        _ => "text/plain",
    }
}

pub fn is_image(mime: &str) -> bool {
    mime.starts_with("image/")
}

pub fn is_text(mime: &str) -> bool {
    mime.starts_with("text/") || mime == "application/json"
}

/// Load one attachment, rooted at the project directory.
pub fn load(root: &Path, candidate: &str) -> Result<Attachment, String> {
    let path = crate::tools::resolve_public(root, candidate)?;
    let metadata = std::fs::metadata(&path).map_err(|error| format!("cannot stat: {error}"))?;
    if metadata.len() > MAX_ATTACHMENT_BYTES {
        return Err(format!(
            "attachment is {} bytes; limit is {MAX_ATTACHMENT_BYTES}",
            metadata.len()
        ));
    }

    let display = path
        .strip_prefix(root)
        .map(|value| value.display().to_string())
        .unwrap_or_else(|_| path.display().to_string());
    let mime = detect_mime(&display);

    if is_image(mime) {
        let bytes = std::fs::read(&path).map_err(|error| format!("cannot read: {error}"))?;
        Ok(Attachment {
            path: display,
            mime: mime.to_string(),
            base64: encode(&bytes),
            text: None,
        })
    } else if is_text(mime) {
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("cannot read text attachment: {error}"))?;
        Ok(Attachment {
            path: display,
            mime: mime.to_string(),
            base64: String::new(),
            text: Some(text),
        })
    } else {
        Err(format!("unsupported attachment type: {mime}"))
    }
}

/// Render text attachments for provider payloads.
pub fn render_text_attachments(attachments: &[Attachment]) -> String {
    let mut output = String::new();
    for attachment in attachments {
        if let Some(text) = &attachment.text {
            output.push_str(&format!(
                "\n<file path=\"{}\">\n{}\n</file>\n",
                attachment.path, text
            ));
        }
    }
    output
}

const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(bytes: &[u8]) -> String {
    let mut output = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        output.push(TABLE[(first >> 2) as usize] as char);
        output.push(TABLE[(((first & 0b11) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            output.push(TABLE[(((second & 0b1111) << 2) | (third >> 6)) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(TABLE[(third & 0b111111) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-attach-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_mime_by_extension() {
        assert_eq!(detect_mime("shot.PNG"), "image/png");
        assert_eq!(detect_mime("notes.md"), "text/markdown");
        assert_eq!(detect_mime("data.bin"), "text/plain");
    }

    #[test]
    fn rejects_oversize() {
        let root = temp("oversize");
        let path = root.join("big.txt");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_ATTACHMENT_BYTES + 1).unwrap();
        let error = load(&root, "big.txt").unwrap_err();
        assert!(error.contains("limit"));
    }

    #[test]
    fn text_file_is_embedded() {
        let root = temp("text");
        std::fs::write(root.join("a.md"), "# hi").unwrap();
        let attachment = load(&root, "a.md").unwrap();
        assert_eq!(attachment.text.as_deref(), Some("# hi"));
        assert!(attachment.base64.is_empty());
    }

    #[test]
    fn base64_known_vectors() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg==");
        assert_eq!(encode(b"fo"), "Zm8=");
        assert_eq!(encode(b"foo"), "Zm9v");
    }

    #[test]
    fn renders_text_attachment() {
        let attachment = Attachment {
            path: "a.md".to_string(),
            mime: "text/markdown".to_string(),
            base64: String::new(),
            text: Some("hello".to_string()),
        };
        let rendered = render_text_attachments(&[attachment]);
        assert!(rendered.contains("<file path=\"a.md\">"));
        assert!(rendered.contains("hello"));
    }
}
