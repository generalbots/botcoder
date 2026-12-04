//! Theme presets and custom colour overrides.

use ratatui::style::Color;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    pub background: Color,
    pub foreground: Color,
    pub accent: Color,
    pub user: Color,
    pub assistant: Color,
    pub tool: Color,
    pub error: Color,
    pub muted: Color,
    pub border: Color,
    pub mode_plan: Color,
    pub mode_build: Color,
}

impl Default for Theme {
    fn default() -> Self {
        preset("dark").unwrap_or(Theme {
            name: "dark".to_string(),
            background: Color::Reset,
            foreground: Color::White,
            accent: Color::Cyan,
            user: Color::Green,
            assistant: Color::Cyan,
            tool: Color::Yellow,
            error: Color::Red,
            muted: Color::DarkGray,
            border: Color::Gray,
            mode_plan: Color::Magenta,
            mode_build: Color::Green,
        })
    }
}

pub fn preset(name: &str) -> Option<Theme> {
    let theme = match name {
        "dark" => Theme {
            name: "dark".to_string(),
            background: Color::Reset,
            foreground: Color::White,
            accent: Color::Cyan,
            user: Color::Green,
            assistant: Color::Cyan,
            tool: Color::Yellow,
            error: Color::Red,
            muted: Color::DarkGray,
            border: Color::Gray,
            mode_plan: Color::Magenta,
            mode_build: Color::Green,
        },
        "light" => Theme {
            name: "light".to_string(),
            background: Color::White,
            foreground: Color::Black,
            accent: Color::Blue,
            user: Color::Green,
            assistant: Color::Blue,
            tool: Color::Magenta,
            error: Color::Red,
            muted: Color::Gray,
            border: Color::DarkGray,
            mode_plan: Color::Magenta,
            mode_build: Color::Green,
        },
        "high-contrast" => Theme {
            name: "high-contrast".to_string(),
            background: Color::Black,
            foreground: Color::White,
            accent: Color::Yellow,
            user: Color::LightGreen,
            assistant: Color::LightCyan,
            tool: Color::LightYellow,
            error: Color::LightRed,
            muted: Color::White,
            border: Color::White,
            mode_plan: Color::LightMagenta,
            mode_build: Color::LightGreen,
        },
        "mono" => Theme {
            name: "mono".to_string(),
            background: Color::Reset,
            foreground: Color::White,
            accent: Color::White,
            user: Color::White,
            assistant: Color::White,
            tool: Color::Gray,
            error: Color::White,
            muted: Color::DarkGray,
            border: Color::Gray,
            mode_plan: Color::White,
            mode_build: Color::White,
        },
        _ => return None,
    };
    Some(theme)
}

/// Resolve a theme by name, applying custom hex overrides from `themes.<name>`.
pub fn resolve(name: &str, raw: &Value) -> (Theme, Vec<String>) {
    let mut warnings = Vec::new();
    let mut theme = preset(name).unwrap_or_else(|| {
        if raw
            .get("themes")
            .and_then(|value| value.get(name))
            .is_some()
        {
            preset("dark").unwrap_or_default()
        } else {
            warnings.push(format!("unknown theme `{name}`; using dark"));
            preset("dark").unwrap_or_default()
        }
    });

    if let Some(overrides) = raw
        .get("themes")
        .and_then(|value| value.get(name))
        .and_then(|value| value.as_object())
    {
        theme.name = name.to_string();
        for (key, value) in overrides {
            let Some(text) = value.as_str() else { continue };
            let Some(color) = parse_hex(text) else {
                warnings.push(format!("invalid colour `{text}` for `{key}`"));
                continue;
            };
            match key.as_str() {
                "background" => theme.background = color,
                "foreground" => theme.foreground = color,
                "accent" => theme.accent = color,
                "user" => theme.user = color,
                "assistant" => theme.assistant = color,
                "tool" => theme.tool = color,
                "error" => theme.error = color,
                "muted" => theme.muted = color,
                "border" => theme.border = color,
                "mode_plan" => theme.mode_plan = color,
                "mode_build" => theme.mode_build = color,
                _ => warnings.push(format!("unknown theme key `{key}`")),
            }
        }
    }

    (theme, warnings)
}

pub fn parse_hex(text: &str) -> Option<Color> {
    let text = text.trim();
    let text = text.strip_prefix('#').unwrap_or(text);
    if text.len() != 6 {
        return None;
    }
    let red = u8::from_str_radix(&text[0..2], 16).ok()?;
    let green = u8::from_str_radix(&text[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&text[4..6], 16).ok()?;
    Some(Color::Rgb(red, green, blue))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colours() {
        assert_eq!(parse_hex("#ff0000"), Some(Color::Rgb(255, 0, 0)));
        assert_eq!(parse_hex("00ff00"), Some(Color::Rgb(0, 255, 0)));
    }

    #[test]
    fn invalid_hex_falls_back() {
        assert_eq!(parse_hex("#zzzzzz"), None);
        let raw = serde_json::json!({"themes": {"dark": {"accent": "#zzzzzz"}}});
        let (theme, warnings) = resolve("dark", &raw);
        assert_eq!(theme.accent, Color::Cyan);
        assert!(!warnings.is_empty());
    }

    #[test]
    fn preset_lookup() {
        assert!(preset("light").is_some());
        assert!(preset("nope").is_none());
    }

    #[test]
    fn custom_overrides_apply() {
        let raw = serde_json::json!({"themes": {"mine": {"accent": "#112233"}}});
        let (theme, warnings) = resolve("mine", &raw);
        assert_eq!(theme.accent, Color::Rgb(0x11, 0x22, 0x33));
        assert!(warnings.is_empty());
    }

    #[test]
    fn unknown_theme_warns() {
        let (theme, warnings) = resolve("does-not-exist", &serde_json::json!({}));
        assert_eq!(theme.name, "dark");
        assert_eq!(warnings.len(), 1);
    }
}
