//! Interval and cron automation jobs.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Trigger {
    Every { every: String },
    Cron { cron: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub name: String,
    pub trigger: Trigger,
    pub prompt: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_turns")]
    pub max_turns: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_turns() -> u32 {
    8
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default)]
pub struct JobStore {
    path: PathBuf,
    jobs: Vec<Job>,
}

impl JobStore {
    pub fn load() -> Self {
        let path = crate::config::config_dir().join("automations.json");
        let jobs = crate::config::read_json(&path)
            .and_then(|value| {
                value
                    .get("jobs")
                    .cloned()
                    .and_then(|jobs| serde_json::from_value::<Vec<Job>>(jobs).ok())
            })
            .unwrap_or_default();
        Self { path, jobs }
    }

    pub fn with_path(path: PathBuf) -> Self {
        let jobs = crate::config::read_json(&path)
            .and_then(|value| {
                value
                    .get("jobs")
                    .cloned()
                    .and_then(|jobs| serde_json::from_value::<Vec<Job>>(jobs).ok())
            })
            .unwrap_or_default();
        Self { path, jobs }
    }

    pub fn jobs(&self) -> &[Job] {
        &self.jobs
    }

    pub fn get(&self, name: &str) -> Option<&Job> {
        self.jobs.iter().find(|job| job.name == name)
    }

    pub fn add(&mut self, job: Job) -> Result<(), String> {
        if self.jobs.iter().any(|existing| existing.name == job.name) {
            return Err(format!("job `{}` already exists", job.name));
        }
        self.jobs.push(job);
        self.save()
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        let before = self.jobs.len();
        self.jobs.retain(|job| job.name != name);
        if self.jobs.len() == before {
            return Err(format!("no job named `{name}`"));
        }
        self.save()
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let body = serde_json::to_string_pretty(&serde_json::json!({"jobs": self.jobs}))
            .map_err(|error| error.to_string())?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|error| error.to_string())?;
        fs::rename(&tmp, &self.path).map_err(|error| error.to_string())
    }
}

/// Parse `15s`, `30m`, `2h`, `1d`.
pub fn parse_duration(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (number, unit) = text.split_at(text.len() - 1);
    let value: u64 = number.parse().ok()?;
    let seconds = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        _ => return None,
    };
    Some(value * seconds)
}

#[derive(Debug, Clone, Copy)]
pub struct CronTime {
    pub minute: u32,
    pub hour: u32,
    pub day: u32,
    pub month: u32,
    pub weekday: u32,
}

/// Convert a Unix timestamp (UTC) into cron fields.
pub fn cron_time_from_unix(seconds: u64) -> CronTime {
    let stamp = crate::session::rfc3339_from_secs(seconds as i64);
    let number = |range: std::ops::Range<usize>| -> u32 {
        stamp
            .get(range)
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
    };
    let days = seconds / 86_400;
    CronTime {
        minute: number(14..16),
        hour: number(11..13),
        day: number(8..10),
        month: number(5..7),
        weekday: ((days + 4) % 7) as u32,
    }
}

/// Match a five-field cron expression.
pub fn cron_matches(expression: &str, time: CronTime) -> bool {
    let fields: Vec<&str> = expression.split_whitespace().collect();
    if fields.len() != 5 {
        return false;
    }
    field_matches(fields[0], time.minute, 0, 59)
        && field_matches(fields[1], time.hour, 0, 23)
        && field_matches(fields[2], time.day, 1, 31)
        && field_matches(fields[3], time.month, 1, 12)
        && field_matches(fields[4], time.weekday, 0, 7)
}

fn field_matches(field: &str, value: u32, min: u32, max: u32) -> bool {
    for part in field.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse::<u32>().ok().filter(|s| *s > 0)),
            None => (part, None),
        };
        if range == "*" {
            let step = step.unwrap_or(1);
            if value >= min && (value - min) % step == 0 {
                return true;
            }
            continue;
        }
        let (low, high) = if let Some((low, high)) = range.split_once('-') {
            let Ok(low) = low.parse::<u32>() else {
                continue;
            };
            let Ok(high) = high.parse::<u32>() else {
                continue;
            };
            (low, high)
        } else {
            let Ok(exact) = range.parse::<u32>() else {
                continue;
            };
            (exact, exact)
        };
        if value >= low && value <= high {
            if let Some(step) = step {
                if (value - low) % step != 0 {
                    continue;
                }
            }
            return true;
        }
        if max == 7 && value == 0 && low == 7 && high == 7 {
            return true;
        }
    }
    false
}

impl Trigger {
    pub fn is_due(&self, last_run: u64, now: u64, time: CronTime) -> bool {
        match self {
            Trigger::Every { every } => match parse_duration(every) {
                Some(seconds) => last_run == 0 || now.saturating_sub(last_run) >= seconds,
                None => false,
            },
            Trigger::Cron { cron } => {
                cron_matches(cron, time) && (last_run == 0 || last_run / 60 != now / 60)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-jobs-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir.join("automations.json")
    }

    fn time(minute: u32) -> CronTime {
        CronTime {
            minute,
            hour: 3,
            day: 1,
            month: 1,
            weekday: 0,
        }
    }

    #[test]
    fn duration_parses_units() {
        assert_eq!(parse_duration("15s"), Some(15));
        assert_eq!(parse_duration("30m"), Some(1_800));
        assert_eq!(parse_duration("2h"), Some(7_200));
        assert_eq!(parse_duration("1d"), Some(86_400));
        assert_eq!(parse_duration("nope"), None);
    }

    #[test]
    fn cron_matches_expected_minute() {
        assert!(cron_matches("0 3 * * *", time(0)));
        assert!(!cron_matches("0 3 * * *", time(1)));
        assert!(cron_matches("*/15 * * * *", time(45)));
        assert!(cron_matches("0,30 3 * * *", time(30)));
        assert!(cron_matches("0 3 1-7 1 *", time(0)));
    }

    #[test]
    fn every_trigger_due() {
        let trigger = Trigger::Every {
            every: "1h".to_string(),
        };
        assert!(trigger.is_due(0, 100, time(0)));
        assert!(!trigger.is_due(100, 100 + 60, time(0)));
        assert!(trigger.is_due(100, 100 + 3_600, time(0)));
    }

    #[test]
    fn cron_trigger_runs_once_per_minute() {
        let trigger = Trigger::Cron {
            cron: "0 3 * * *".to_string(),
        };
        let now = 60;
        assert!(trigger.is_due(0, now, time(0)));
        assert!(!trigger.is_due(now, now, time(0)));
    }

    #[test]
    fn store_roundtrip_and_duplicate() {
        let path = temp();
        let mut store = JobStore::with_path(path.clone());
        store
            .add(Job {
                name: "a".to_string(),
                trigger: Trigger::Every {
                    every: "1h".to_string(),
                },
                prompt: "p".to_string(),
                provider: String::new(),
                model: String::new(),
                max_turns: 8,
                enabled: true,
            })
            .unwrap();
        assert!(store
            .add(Job {
                name: "a".to_string(),
                trigger: Trigger::Every {
                    every: "1h".to_string()
                },
                prompt: "p".to_string(),
                provider: String::new(),
                model: String::new(),
                max_turns: 8,
                enabled: true,
            })
            .is_err());

        let reloaded = JobStore::with_path(path);
        assert_eq!(reloaded.jobs().len(), 1);
    }
}
