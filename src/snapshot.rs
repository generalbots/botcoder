//! File snapshots, undo, redo and revert.
//!
//! Before a mutating tool touches a file, its previous bytes are recorded per
//! turn. Manifests live under `.vibe/snapshots/<session>/<turn>.json`.

use crate::session::now_rfc3339;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileSnapshot {
    pub path: String,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
    #[serde(default)]
    pub skipped: bool,
    #[serde(default)]
    pub shell: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnSnapshot {
    pub turn: u32,
    pub session: String,
    pub created_at: String,
    #[serde(default)]
    pub shell: bool,
    pub files: Vec<FileSnapshot>,
}

#[derive(Debug, Clone)]
pub struct SnapshotStore {
    dir: PathBuf,
    session: String,
    turn: u32,
    enabled: bool,
    files: BTreeMap<String, FileSnapshot>,
}

impl SnapshotStore {
    pub fn new(dir: PathBuf, session: &str, turn: u32, enabled: bool) -> Self {
        Self {
            dir,
            session: session.to_string(),
            turn,
            enabled,
            files: BTreeMap::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn turn(&self) -> u32 {
        self.turn
    }

    pub fn begin_turn(&mut self, session: &str, turn: u32) {
        self.session = session.to_string();
        self.turn = turn;
        self.files.clear();
    }

    /// Capture the current bytes before a mutation.
    pub fn before(&mut self, root: &Path, relative: &str) {
        if !self.enabled {
            return;
        }
        let path = root.join(relative);
        let bytes = fs::read(&path).ok();
        if let Some(existing) = bytes.as_ref() {
            if existing.len() > 2 * 1024 * 1024 {
                self.files.insert(
                    relative.to_string(),
                    FileSnapshot {
                        path: relative.to_string(),
                        before: None,
                        after: None,
                        skipped: true,
                        shell: false,
                    },
                );
                return;
            }
        }
        self.files
            .entry(relative.to_string())
            .or_insert(FileSnapshot {
                path: relative.to_string(),
                before: bytes,
                after: None,
                skipped: false,
                shell: false,
            });
    }

    /// Record the bytes after a mutation.
    pub fn after(&mut self, root: &Path, relative: &str) {
        if !self.enabled {
            return;
        }
        let bytes = fs::read(root.join(relative)).ok();
        if let Some(entry) = self.files.get_mut(relative) {
            entry.after = bytes;
        } else {
            self.files.insert(
                relative.to_string(),
                FileSnapshot {
                    path: relative.to_string(),
                    before: None,
                    after: bytes,
                    skipped: false,
                    shell: false,
                },
            );
        }
    }

    pub fn commit(&mut self) -> Result<Option<PathBuf>, String> {
        if !self.enabled || self.files.is_empty() {
            return Ok(None);
        }
        let snapshot = TurnSnapshot {
            turn: self.turn,
            session: self.session.clone(),
            created_at: now_rfc3339(),
            shell: false,
            files: self.files.values().cloned().collect(),
        };
        let dir = self.dir.join(&self.session);
        fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let path = dir.join(format!("{}.json", self.turn));
        let tmp = dir.join(format!("{}.json.tmp", self.turn));
        let body = serde_json::to_string_pretty(&snapshot).map_err(|error| error.to_string())?;
        fs::write(&tmp, body).map_err(|error| error.to_string())?;
        fs::rename(&tmp, &path).map_err(|error| error.to_string())?;
        self.files.clear();
        Ok(Some(path))
    }

    pub fn latest(dir: &Path, session: &str) -> Result<Option<TurnSnapshot>, String> {
        let dir = dir.join(session);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(None);
        };
        let mut turns = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            if let Ok(snapshot) = read_snapshot(&path) {
                turns.push(snapshot);
            }
        }
        turns.sort_by_key(|snapshot| snapshot.turn);
        Ok(turns.pop())
    }

    pub fn list(dir: &Path, session: &str) -> Vec<u32> {
        let dir = dir.join(session);
        let mut turns = Vec::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|value| value.to_str()) == Some("json") {
                    if let Ok(snapshot) = read_snapshot(&path) {
                        turns.push(snapshot.turn);
                    }
                }
            }
        }
        turns.sort_unstable();
        turns
    }

    /// Restore the newest manifest. Returns restored paths.
    pub fn undo_last(
        dir: &Path,
        root: &Path,
        session: &str,
        force: bool,
    ) -> Result<Vec<String>, String> {
        let snapshot = Self::latest(dir, session)?.ok_or_else(|| "nothing to undo".to_string())?;
        let mut restored = Vec::new();

        for file in &snapshot.files {
            if file.skipped {
                return Err(format!("{} was too large to snapshot", file.path));
            }
            let path = crate::tools::resolve_public(root, &file.path)?;
            let current = fs::read(&path).ok();
            if !force && current != file.after {
                return Err(format!(
                    "{} changed on disk since the snapshot; run undo with force",
                    file.path
                ));
            }
        }

        for file in &snapshot.files {
            let path = root.join(&file.path);
            match &file.before {
                Some(bytes) => {
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                    }
                    fs::write(&path, bytes).map_err(|error| error.to_string())?;
                }
                None => {
                    if path.exists() {
                        fs::remove_file(&path).map_err(|error| error.to_string())?;
                    }
                }
            }
            restored.push(file.path.clone());
        }

        let manifest = dir.join(session).join(format!("{}.json", snapshot.turn));
        let undone = dir
            .join(session)
            .join(format!("{}.undone.json", snapshot.turn));
        let _ = fs::rename(manifest, undone);
        Ok(restored)
    }

    /// Re-apply the most recently undone manifest.
    pub fn redo_last(dir: &Path, root: &Path, session: &str) -> Result<Vec<String>, String> {
        let session_dir = dir.join(session);
        let Ok(entries) = fs::read_dir(&session_dir) else {
            return Err("nothing to redo".to_string());
        };

        let mut candidates: Vec<(u32, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            if !name.ends_with(".undone.json") {
                continue;
            }
            if let Some(turn) = name
                .strip_suffix(".undone.json")
                .and_then(|value| value.parse::<u32>().ok())
            {
                candidates.push((turn, path));
            }
        }
        candidates.sort_by_key(|(turn, _)| *turn);
        let (turn, path) = candidates
            .pop()
            .ok_or_else(|| "nothing to redo".to_string())?;

        let snapshot = read_snapshot(&path)?;
        let mut restored = Vec::new();
        for file in &snapshot.files {
            let target = crate::tools::resolve_public(root, &file.path)?;
            match &file.after {
                Some(bytes) => {
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                    }
                    fs::write(&target, bytes).map_err(|error| error.to_string())?;
                }
                None => {
                    if target.exists() {
                        fs::remove_file(&target).map_err(|error| error.to_string())?;
                    }
                }
            }
            restored.push(file.path.clone());
        }

        fs::rename(&path, session_dir.join(format!("{turn}.json")))
            .map_err(|error| error.to_string())?;
        Ok(restored)
    }

    pub fn diff_last(dir: &Path, session: &str) -> Result<String, String> {
        let snapshot = Self::latest(dir, session)?.ok_or_else(|| "no snapshot".to_string())?;
        let mut output = String::new();
        for file in &snapshot.files {
            output.push_str(&format!("--- a/{}\n+++ b/{}\n", file.path, file.path));
            match (&file.before, &file.after) {
                (Some(before), Some(after)) => {
                    let old = String::from_utf8_lossy(before);
                    let new = String::from_utf8_lossy(after);
                    for line in old.lines() {
                        if !new.lines().any(|candidate| candidate == line) {
                            output.push_str(&format!("-{line}\n"));
                        }
                    }
                    for line in new.lines() {
                        if !old.lines().any(|candidate| candidate == line) {
                            output.push_str(&format!("+{line}\n"));
                        }
                    }
                }
                (None, Some(after)) => {
                    for line in String::from_utf8_lossy(after).lines() {
                        output.push_str(&format!("+{line}\n"));
                    }
                }
                (Some(before), None) => {
                    for line in String::from_utf8_lossy(before).lines() {
                        output.push_str(&format!("-{line}\n"));
                    }
                }
                (None, None) => output.push_str("(no content)\n"),
            }
        }
        Ok(output)
    }

    pub fn prune(dir: &Path, session: &str, max_turns: usize) {
        let mut turns = Self::list(dir, session);
        while turns.len() > max_turns {
            let turn = turns.remove(0);
            let _ = fs::remove_file(dir.join(session).join(format!("{turn}.json")));
            let _ = fs::remove_file(dir.join(session).join(format!("{turn}.undone.json")));
        }
    }
}

fn read_snapshot(path: &Path) -> Result<TurnSnapshot, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vibe-snapshot-{name}-{}-{}",
            std::process::id(),
            now_rfc3339().replace(':', "")
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn restore_exact_bytes() {
        let root = temp("restore");
        let snap = temp("restore-snap");
        let file = root.join("a.txt");
        fs::write(&file, "before").unwrap();

        let mut store = SnapshotStore::new(snap.clone(), "s1", 1, true);
        store.before(&root, "a.txt");
        fs::write(&file, "after").unwrap();
        store.after(&root, "a.txt");
        store.commit().unwrap();

        let restored = SnapshotStore::undo_last(&snap, &root, "s1", false).unwrap();
        assert_eq!(restored, vec!["a.txt"]);
        assert_eq!(fs::read_to_string(&file).unwrap(), "before");
    }

    #[test]
    fn undo_removes_created_file() {
        let root = temp("create");
        let snap = temp("create-snap");
        let mut store = SnapshotStore::new(snap.clone(), "s2", 1, true);
        store.before(&root, "new.txt");
        fs::write(root.join("new.txt"), "new").unwrap();
        store.after(&root, "new.txt");
        store.commit().unwrap();

        SnapshotStore::undo_last(&snap, &root, "s2", false).unwrap();
        assert!(!root.join("new.txt").exists());
    }

    #[test]
    fn refuses_external_modification() {
        let root = temp("conflict");
        let snap = temp("conflict-snap");
        let file = root.join("a.txt");
        fs::write(&file, "one").unwrap();
        let mut store = SnapshotStore::new(snap.clone(), "s3", 1, true);
        store.before(&root, "a.txt");
        fs::write(&file, "two").unwrap();
        store.after(&root, "a.txt");
        store.commit().unwrap();
        fs::write(&file, "external").unwrap();

        let error = SnapshotStore::undo_last(&snap, &root, "s3", false).unwrap_err();
        assert!(error.contains("changed on disk"));
    }

    #[test]
    fn redo_after_undo_restores_after() {
        let root = temp("redo");
        let snap = temp("redo-snap");
        let file = root.join("a.txt");
        fs::write(&file, "before").unwrap();
        let mut store = SnapshotStore::new(snap.clone(), "s6", 1, true);
        store.before(&root, "a.txt");
        fs::write(&file, "after").unwrap();
        store.after(&root, "a.txt");
        store.commit().unwrap();

        SnapshotStore::undo_last(&snap, &root, "s6", false).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "before");
        SnapshotStore::redo_last(&snap, &root, "s6").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "after");
    }

    #[test]
    fn diff_contains_markers() {
        let root = temp("diff");
        let snap = temp("diff-snap");
        let file = root.join("a.txt");
        fs::write(&file, "old line").unwrap();
        let mut store = SnapshotStore::new(snap.clone(), "s4", 1, true);
        store.before(&root, "a.txt");
        fs::write(&file, "new line").unwrap();
        store.after(&root, "a.txt");
        store.commit().unwrap();

        let diff = SnapshotStore::diff_last(&snap, "s4").unwrap();
        assert!(diff.contains("-old line"));
        assert!(diff.contains("+new line"));
    }

    #[test]
    fn prune_keeps_limit() {
        let root = temp("prune");
        let snap = temp("prune-snap");
        for turn in 1..=5 {
            let mut store = SnapshotStore::new(snap.clone(), "s5", turn, true);
            store.before(&root, "x.txt");
            fs::write(root.join("x.txt"), format!("v{turn}")).unwrap();
            store.after(&root, "x.txt");
            store.commit().unwrap();
        }
        SnapshotStore::prune(&snap, "s5", 2);
        assert_eq!(SnapshotStore::list(&snap, "s5"), vec![4, 5]);
    }
}
