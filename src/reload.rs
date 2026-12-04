//! File modification watcher for hot reload.

use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug)]
pub struct Watcher {
    entries: Vec<(PathBuf, Option<SystemTime>)>,
}

impl Watcher {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let entries = paths
            .into_iter()
            .map(|path| {
                let stamp = stamp(&path);
                (path, stamp)
            })
            .collect();
        Self { entries }
    }

    /// Return paths whose modification time changed since the last poll.
    pub fn poll(&mut self) -> Vec<PathBuf> {
        let mut changed = Vec::new();
        for (path, previous) in &mut self.entries {
            let current = stamp(path);
            if current != *previous {
                *previous = current;
                if current.is_some() {
                    changed.push(path.clone());
                }
            }
        }
        changed
    }

    /// Return every path that currently exists, regardless of mtime.
    pub fn force(&mut self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        for (path, previous) in &mut self.entries {
            *previous = stamp(path);
            if previous.is_some() {
                paths.push(path.clone());
            }
        }
        paths
    }

    pub fn track(&mut self, path: PathBuf) {
        if self.entries.iter().any(|(item, _)| item == &path) {
            return;
        }
        let stamp = stamp(&path);
        self.entries.push((path, stamp));
    }
}

fn stamp(path: &PathBuf) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-reload-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_mtime_change() {
        let dir = temp("detect");
        let path = dir.join("config.json");
        fs::write(&path, "{}").unwrap();

        let mut watcher = Watcher::new(vec![path.clone()]);
        assert!(watcher.poll().is_empty());

        let handle = fs::File::options().write(true).open(&path).unwrap();
        handle
            .set_modified(SystemTime::now() + Duration::from_secs(5))
            .unwrap();

        assert_eq!(watcher.poll(), vec![path]);
    }

    #[test]
    fn missing_file_is_not_reported() {
        let dir = temp("missing");
        let mut watcher = Watcher::new(vec![dir.join("nope.json")]);
        assert!(watcher.poll().is_empty());
    }

    #[test]
    fn force_returns_existing_paths() {
        let dir = temp("force");
        let path = dir.join("a.json");
        fs::write(&path, "{}").unwrap();
        let mut watcher = Watcher::new(vec![path.clone()]);
        assert_eq!(watcher.force(), vec![path]);
    }

    #[test]
    fn track_adds_once() {
        let dir = temp("track");
        let path = dir.join("b.json");
        fs::write(&path, "{}").unwrap();
        let mut watcher = Watcher::new(Vec::new());
        watcher.track(path.clone());
        watcher.track(path.clone());
        assert_eq!(watcher.force().len(), 1);
    }
}
