//! Tiny frontmatter parser shared by skills and commands.
//!
//! Accepts `---` delimited `key: value` headers. No YAML dependency.

use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Frontmatter {
    pub fields: BTreeMap<String, String>,
    pub body: String,
}

/// Parse a document that begins with a frontmatter block.
pub fn parse(text: &str) -> Option<Frontmatter> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let first_end = text.find('\n')?;
    if text[..first_end].trim() != "---" {
        return None;
    }

    let rest = &text[first_end + 1..];
    let mut fields = BTreeMap::new();
    let mut offset = 0usize;
    let mut closed = false;

    for line in rest.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        offset += line.len();
        let trimmed = content.trim();
        if trimmed == "---" {
            closed = true;
            break;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        fields.insert(key.trim().to_string(), unquote(value.trim()));
    }

    if !closed {
        return None;
    }

    let body = rest.get(offset..).unwrap_or("").trim_start().to_string();
    Some(Frontmatter { fields, body })
}

fn unquote(value: &str) -> String {
    if value.len() >= 2 {
        let bytes = value.as_bytes();
        if (bytes[0] == b'"' && bytes[value.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[value.len() - 1] == b'\'')
        {
            return value[1..value.len() - 1].to_string();
        }
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fields_and_body() {
        let document = "---\nname: demo\ndescription: \"quoted value\"\n---\n# Body\n";
        let parsed = parse(document).unwrap();
        assert_eq!(parsed.fields.get("name").unwrap(), "demo");
        assert_eq!(parsed.fields.get("description").unwrap(), "quoted value");
        assert!(parsed.body.starts_with("# Body"));
    }

    #[test]
    fn rejects_missing_block() {
        assert!(parse("# no frontmatter").is_none());
    }

    #[test]
    fn rejects_unclosed_block() {
        assert!(parse("---\nname: x\n").is_none());
    }

    #[test]
    fn ignores_comments_and_blank_lines() {
        let parsed = parse("---\n# comment\n\nname: x\n---\nbody").unwrap();
        assert_eq!(parsed.fields.len(), 1);
    }

    #[test]
    fn keeps_colons_in_values() {
        let parsed = parse("---\ntitle: a: b\n---\nx").unwrap();
        assert_eq!(parsed.fields.get("title").unwrap(), "a: b");
    }
}
