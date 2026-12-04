//! Usage ledger and per-provider quotas.

use crate::session::now_rfc3339;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageEntry {
    pub ts: String,
    pub provider: String,
    pub model: String,
    pub prompt: u32,
    pub completion: u32,
    pub cost_usd: f64,
    pub ok: bool,
    pub status: u16,
}

#[derive(Debug, Clone, Default)]
pub struct ProviderUsage {
    pub requests: u32,
    pub tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone)]
pub struct Ledger {
    path: PathBuf,
}

impl Ledger {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_ledger() -> Self {
        Self::new(crate::config::config_dir().join("usage.jsonl"))
    }

    pub fn append(&self, entry: &UsageEntry) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|error| error.to_string())?;
        let line = serde_json::to_string(entry).map_err(|error| error.to_string())?;
        writeln!(file, "{line}").map_err(|error| error.to_string())
    }

    pub fn entries(&self) -> Vec<UsageEntry> {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        text.lines()
            .filter_map(|line| serde_json::from_str::<UsageEntry>(line).ok())
            .collect()
    }

    pub fn today(&self) -> Vec<UsageEntry> {
        let today = now_rfc3339();
        let today = &today[..10];
        self.entries()
            .into_iter()
            .filter(|entry| entry.ts.starts_with(today))
            .collect()
    }

    pub fn totals(&self) -> std::collections::BTreeMap<String, ProviderUsage> {
        let mut totals = std::collections::BTreeMap::new();
        for entry in self.today() {
            let usage = totals
                .entry(entry.provider.clone())
                .or_insert_with(ProviderUsage::default);
            usage.requests += 1;
            usage.tokens += entry.prompt as u64 + entry.completion as u64;
            usage.cost_usd += entry.cost_usd;
        }
        totals
    }

    pub fn spent_today(&self) -> f64 {
        self.today().iter().map(|entry| entry.cost_usd).sum()
    }

    pub fn requests_today(&self, provider: &str) -> u32 {
        self.today()
            .iter()
            .filter(|entry| entry.provider == provider)
            .count() as u32
    }

    pub fn quota_remaining(&self, provider: &str, limit: u32) -> u32 {
        limit.saturating_sub(self.requests_today(provider))
    }

    pub fn reset(&self) -> Result<PathBuf, String> {
        if !self.path.exists() {
            return Ok(self.path.clone());
        }
        let stamp = now_rfc3339().replace(':', "-");
        let archive = self.path.with_file_name(format!("usage-{stamp}.jsonl"));
        fs::rename(&self.path, &archive).map_err(|error| error.to_string())?;
        Ok(archive)
    }

    pub fn render(&self) -> String {
        let totals = self.totals();
        if totals.is_empty() {
            return "no usage recorded today".to_string();
        }
        totals
            .iter()
            .map(|(provider, usage)| {
                format!(
                    "{provider:<16} {:>4} requests  {:>10} tokens  ${:.4}",
                    usage.requests, usage.tokens, usage.cost_usd
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-usage-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir.join("usage.jsonl")
    }

    fn entry(provider: &str, cost: f64) -> UsageEntry {
        UsageEntry {
            ts: now_rfc3339(),
            provider: provider.to_string(),
            model: "m".to_string(),
            prompt: 10,
            completion: 5,
            cost_usd: cost,
            ok: true,
            status: 200,
        }
    }

    #[test]
    fn daily_totals() {
        let ledger = Ledger::new(temp());
        ledger.append(&entry("a", 0.5)).unwrap();
        ledger.append(&entry("a", 0.25)).unwrap();
        ledger.append(&entry("b", 1.0)).unwrap();
        let totals = ledger.totals();
        assert_eq!(totals["a"].requests, 2);
        assert!((totals["a"].cost_usd - 0.75).abs() < 1e-9);
        assert!((ledger.spent_today() - 1.75).abs() < 1e-9);
    }

    #[test]
    fn quota_remaining() {
        let ledger = Ledger::new(temp());
        ledger.append(&entry("a", 0.0)).unwrap();
        assert_eq!(ledger.quota_remaining("a", 5), 4);
        assert_eq!(ledger.quota_remaining("a", 1), 0);
    }

    #[test]
    fn reset_archives() {
        let path = temp();
        let ledger = Ledger::new(path.clone());
        ledger.append(&entry("a", 0.0)).unwrap();
        let archive = ledger.reset().unwrap();
        assert!(archive.exists());
        assert!(!path.exists());
    }

    #[test]
    fn corrupt_lines_are_skipped() {
        let path = temp();
        fs::write(&path, "{bad}\n").unwrap();
        assert!(Ledger::new(path).entries().is_empty());
    }
}
