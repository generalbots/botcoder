//! Session persistence.
//!
//! Sessions are pretty-printed JSON documents with atomic writes. No database.

use crate::llm::{Message, Usage};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default = "current_schema")]
    pub schema: u32,
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub title: String,
    pub provider: String,
    pub model: String,
    pub project_root: String,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub compactions: u32,
}

fn current_schema() -> u32 {
    1
}

#[derive(Debug, Clone)]
pub struct SessionMeta {
    pub id: String,
    pub updated_at: String,
    pub model: String,
    pub title: String,
    pub messages: usize,
}

impl Session {
    pub fn new(provider: &str, model: &str, project_root: &str) -> Self {
        let now = now_rfc3339();
        Self {
            schema: current_schema(),
            id: new_id(),
            created_at: now.clone(),
            updated_at: now,
            title: String::new(),
            provider: provider.to_string(),
            model: model.to_string(),
            project_root: project_root.to_string(),
            messages: Vec::new(),
            usage: Usage::default(),
            compactions: 0,
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = now_rfc3339();
    }

    /// Derive a short title from the first user message.
    pub fn ensure_title(&mut self, text: &str) {
        if !self.title.trim().is_empty() {
            return;
        }
        let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        self.title = collapsed.chars().take(60).collect();
    }

    pub fn add_usage(&mut self, usage: Option<&Usage>) {
        if let Some(usage) = usage {
            self.usage.prompt_tokens = self.usage.prompt_tokens.saturating_add(usage.prompt_tokens);
            self.usage.completion_tokens = self
                .usage
                .completion_tokens
                .saturating_add(usage.completion_tokens);
            self.usage.total_tokens = self.usage.total_tokens.saturating_add(usage.total_tokens);
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    dir: PathBuf,
}

impl SessionStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn default_store() -> Self {
        Self::new(crate::config::sessions_dir())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn save(&self, session: &mut Session) -> Result<(), String> {
        session.touch();
        fs::create_dir_all(&self.dir).map_err(|error| error.to_string())?;
        let path = self.dir.join(format!("{}.json", session.id));
        let tmp = self.dir.join(format!("{}.json.tmp", session.id));
        let body = serde_json::to_string_pretty(session).map_err(|error| error.to_string())?;
        fs::write(&tmp, body).map_err(|error| error.to_string())?;
        fs::rename(&tmp, &path).map_err(|error| error.to_string())
    }

    pub fn load(&self, selector: &str) -> Result<Session, String> {
        if selector == "latest" {
            return self.latest();
        }

        let exact = self.dir.join(format!("{selector}.json"));
        if exact.is_file() {
            return read_session(&exact);
        }

        let mut matches = Vec::new();
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                if name.ends_with(".json") && name.starts_with(selector) {
                    matches.push(path);
                }
            }
        }

        match matches.len() {
            0 => Err(format!("no session matches `{selector}`")),
            1 => read_session(&matches[0]),
            _ => {
                let ids: Vec<String> = matches
                    .iter()
                    .filter_map(|path| path.file_stem().and_then(|stem| stem.to_str()))
                    .map(ToString::to_string)
                    .collect();
                Err(format!(
                    "session prefix `{selector}` is ambiguous: {}",
                    ids.join(", ")
                ))
            }
        }
    }

    pub fn latest(&self) -> Result<Session, String> {
        let mut sessions = self.list();
        sessions.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        let first = sessions
            .first()
            .ok_or_else(|| "no saved sessions".to_string())?;
        self.load(&first.id)
    }

    pub fn list(&self) -> Vec<SessionMeta> {
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return out;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            if let Ok(session) = read_session(&path) {
                out.push(SessionMeta {
                    id: session.id,
                    updated_at: session.updated_at,
                    model: session.model,
                    title: session.title,
                    messages: session.messages.len(),
                });
            }
        }
        out.sort_by(|left, right| right.updated_at.cmp(&left.updated_at));
        out
    }

    pub fn delete(&self, selector: &str) -> Result<(), String> {
        let session = self.load(selector)?;
        let path = self.dir.join(format!("{}.json", session.id));
        fs::remove_file(path).map_err(|error| error.to_string())
    }
}

fn read_session(path: &Path) -> Result<Session, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let session: Session = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    if session.schema != current_schema() {
        return Err(format!("unsupported session schema {}", session.schema));
    }
    Ok(session)
}

/// 32 hex characters, unique within and across bursts.
pub fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let count = COUNTER.fetch_add(1, Ordering::SeqCst);

    let mut hasher = DefaultHasher::new();
    nanos.hash(&mut hasher);
    count.hash(&mut hasher);
    process::id().hash(&mut hasher);
    let prefix = hasher.finish();

    format!("{prefix:016x}{:016x}", nanos ^ count.rotate_left(7))
}

pub fn now_rfc3339() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    rfc3339_from_secs(seconds)
}

pub fn rfc3339_from_secs(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let remainder = seconds.rem_euclid(86_400);
    let (hour, minute, second) = (remainder / 3_600, (remainder % 3_600) / 60, remainder % 60);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(name: &str) -> SessionStore {
        let dir = std::env::temp_dir().join(format!(
            "vibe-session-{name}-{}-{}",
            process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        SessionStore::new(dir)
    }

    #[test]
    fn roundtrip_save_load() {
        let store = temp_store("roundtrip");
        let mut session = Session::new("p", "m", "/tmp");
        session.messages.push(Message::user("hello"));
        store.save(&mut session).unwrap();

        let loaded = store.load(&session.id).unwrap();
        assert_eq!(loaded.messages.len(), 1);
        assert_eq!(loaded.messages[0].content, "hello");
    }

    #[test]
    fn ids_are_unique_in_a_burst() {
        let ids: std::collections::HashSet<String> = (0..1000).map(|_| new_id()).collect();
        assert_eq!(ids.len(), 1000);
        for id in ids {
            assert_eq!(id.len(), 32);
            assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn corrupt_file_is_skipped() {
        let store = temp_store("corrupt");
        fs::create_dir_all(&store.dir).unwrap();
        fs::write(store.dir.join("bad.json"), "{not json").unwrap();
        let mut session = Session::new("p", "m", "/tmp");
        store.save(&mut session).unwrap();
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn atomic_write_leaves_no_tmp() {
        let store = temp_store("atomic");
        let mut session = Session::new("p", "m", "/tmp");
        store.save(&mut session).unwrap();
        let leftovers: Vec<_> = fs::read_dir(&store.dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.path().extension().and_then(|v| v.to_str()) == Some("tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn prefix_resolution_detects_ambiguity() {
        let store = temp_store("prefix");
        let mut first = Session::new("p", "m", "/tmp");
        first.id = "abcdef00000000000000000000000001".to_string();
        let mut second = Session::new("p", "m", "/tmp");
        second.id = "abcdef00000000000000000000000002".to_string();
        store.save(&mut first).unwrap();
        store.save(&mut second).unwrap();

        let error = store.load("abcdef").unwrap_err();
        assert!(error.contains("ambiguous"));
    }

    #[test]
    fn title_comes_from_first_message() {
        let mut session = Session::new("p", "m", "/tmp");
        session.ensure_title("  fix   the   flaky test  ");
        assert_eq!(session.title, "fix the flaky test");
    }

    #[test]
    fn rfc3339_epoch() {
        assert_eq!(rfc3339_from_secs(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339_from_secs(1_700_000_000), "2023-11-14T22:13:20Z");
    }
}
