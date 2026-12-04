//! Keybinding parsing and conflict detection.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quit,
    Edit,
    Send,
    Cancel,
    ScrollUp,
    ScrollDown,
    PageUp,
    PageDown,
    ScrollTop,
    ScrollBottom,
    ToolUp,
    ToolDown,
    TogglePlan,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::Quit => "quit",
            Action::Edit => "edit",
            Action::Send => "send",
            Action::Cancel => "cancel",
            Action::ScrollUp => "scroll_up",
            Action::ScrollDown => "scroll_down",
            Action::PageUp => "scroll_page_up",
            Action::PageDown => "scroll_page_down",
            Action::ScrollTop => "scroll_top",
            Action::ScrollBottom => "scroll_bottom",
            Action::ToolUp => "tool_pane_up",
            Action::ToolDown => "tool_pane_down",
            Action::TogglePlan => "toggle_plan",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "quit" => Action::Quit,
            "edit" => Action::Edit,
            "send" => Action::Send,
            "cancel" => Action::Cancel,
            "scroll_up" => Action::ScrollUp,
            "scroll_down" => Action::ScrollDown,
            "scroll_page_up" => Action::PageUp,
            "scroll_page_down" => Action::PageDown,
            "scroll_top" => Action::ScrollTop,
            "scroll_bottom" => Action::ScrollBottom,
            "tool_pane_up" => Action::ToolUp,
            "tool_pane_down" => Action::ToolDown,
            "toggle_plan" => Action::TogglePlan,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Bindings {
    map: BTreeMap<String, Action>,
}

impl Default for Bindings {
    fn default() -> Self {
        let mut bindings = Bindings {
            map: BTreeMap::new(),
        };
        for (action, keys) in default_pairs() {
            for key in keys {
                bindings.map.insert(key.to_string(), action);
            }
        }
        bindings
    }
}

fn default_pairs() -> Vec<(Action, Vec<&'static str>)> {
    vec![
        (Action::Quit, vec!["q"]),
        (Action::Edit, vec!["i"]),
        (Action::Send, vec!["enter"]),
        (Action::Cancel, vec!["esc"]),
        (Action::ScrollUp, vec!["up", "k"]),
        (Action::ScrollDown, vec!["down", "j"]),
        (Action::PageUp, vec!["pageup"]),
        (Action::PageDown, vec!["pagedown"]),
        (Action::ScrollTop, vec!["home"]),
        (Action::ScrollBottom, vec!["end"]),
        (Action::ToolUp, vec!["w"]),
        (Action::ToolDown, vec!["s"]),
        (Action::TogglePlan, vec!["ctrl+p"]),
    ]
}

impl Bindings {
    pub fn from_config(raw: &Value) -> Result<Self, String> {
        let mut bindings = Bindings::default();
        let Some(overrides) = raw.get("keybinds").and_then(|value| value.as_object()) else {
            return Ok(bindings);
        };

        for (name, value) in overrides {
            let Some(action) = Action::parse(name) else {
                return Err(format!("unknown keybind action `{name}`"));
            };
            let keys = match value {
                Value::String(single) => vec![single.clone()],
                Value::Array(items) => items
                    .iter()
                    .filter_map(|item| item.as_str().map(ToString::to_string))
                    .collect(),
                _ => return Err(format!("keybind `{name}` must be a string or array")),
            };
            for key in keys {
                let normalized = normalize_key(&key)?;
                if let Some(existing) = bindings.map.get(&normalized) {
                    if *existing != action {
                        return Err(format!(
                            "key `{key}` is bound to both `{}` and `{}`",
                            existing.as_str(),
                            action.as_str()
                        ));
                    }
                }
                bindings.map.insert(normalized, action);
            }
        }
        Ok(bindings)
    }

    pub fn resolve(&self, key: &KeyEvent) -> Option<Action> {
        let name = key_string(key);
        self.map.get(&name).copied()
    }

    pub fn binding(&self, action: Action) -> Option<&str> {
        self.map
            .iter()
            .find(|(_, value)| **value == action)
            .map(|(key, _)| key.as_str())
    }
}

pub fn key_string(key: &KeyEvent) -> String {
    let mut prefix = String::new();
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        prefix.push_str("ctrl+");
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        prefix.push_str("alt+");
    }
    let code = match key.code {
        KeyCode::Char(character) => character.to_ascii_lowercase().to_string(),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Esc => "esc".to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Delete => "delete".to_string(),
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::Left => "left".to_string(),
        KeyCode::Right => "right".to_string(),
        KeyCode::PageUp => "pageup".to_string(),
        KeyCode::PageDown => "pagedown".to_string(),
        KeyCode::Home => "home".to_string(),
        KeyCode::End => "end".to_string(),
        other => format!("{other:?}").to_ascii_lowercase(),
    };
    format!("{prefix}{code}")
}

fn normalize_key(key: &str) -> Result<String, String> {
    let key = key.trim().to_ascii_lowercase();
    let allowed = [
        "enter",
        "esc",
        "tab",
        "backspace",
        "delete",
        "up",
        "down",
        "left",
        "right",
        "pageup",
        "pagedown",
        "home",
        "end",
    ];
    if allowed.contains(&key.as_str()) {
        return Ok(key);
    }
    if let Some(character) = key.strip_prefix("ctrl+") {
        if character.chars().count() == 1 {
            return Ok(format!("ctrl+{character}"));
        }
    }
    if let Some(character) = key.strip_prefix("alt+") {
        if character.chars().count() == 1 {
            return Ok(format!("alt+{character}"));
        }
    }
    if key.chars().count() == 1 {
        return Ok(key);
    }
    Err(format!("invalid key `{key}`"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventState;

    fn event(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent {
            code,
            modifiers,
            kind: crossterm::event::KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    #[test]
    fn parses_ctrl_combo() {
        let raw = serde_json::json!({"keybinds": {"toggle_plan": ["ctrl+p"]}});
        let bindings = Bindings::from_config(&raw).unwrap();
        let resolved = bindings.resolve(&event(KeyCode::Char('p'), KeyModifiers::CONTROL));
        assert_eq!(resolved, Some(Action::TogglePlan));
    }

    #[test]
    fn detects_conflict() {
        let raw = serde_json::json!({"keybinds": {"quit": ["j"]}});
        let error = Bindings::from_config(&raw).unwrap_err();
        assert!(error.contains("bound to both"));
    }

    #[test]
    fn defaults_when_empty() {
        let bindings = Bindings::from_config(&serde_json::json!({})).unwrap();
        assert_eq!(
            bindings.resolve(&event(KeyCode::Char('q'), KeyModifiers::NONE)),
            Some(Action::Quit)
        );
    }

    #[test]
    fn rejects_unknown_action() {
        let raw = serde_json::json!({"keybinds": {"nope": ["x"]}});
        assert!(Bindings::from_config(&raw).is_err());
    }

    #[test]
    fn remap_scroll_up() {
        let raw = serde_json::json!({"keybinds": {"scroll_up": ["u"]}});
        let bindings = Bindings::from_config(&raw).unwrap();
        assert_eq!(
            bindings.resolve(&event(KeyCode::Char('u'), KeyModifiers::NONE)),
            Some(Action::ScrollUp)
        );
    }
}
