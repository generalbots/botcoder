# Add file snapshots, undo and revert

**Product:** General Bots Vibe CLI
**Priority:** P0
**Type:** feature
**Depends on:** 03 (sessions)

## Problem

The agent edits files in place. A bad edit can destroy work, and there is no way
to inspect or reverse what a turn changed.

## Goal

Record every file mutation per turn, expose a diff, and support undoing the last
turn or reverting to any recorded turn.

## Snapshot model

Before a mutating tool touches a file, capture its current state:

```rust
pub struct FileSnapshot {
    pub path: String,          // relative to project root
    pub before: Option<Vec<u8>>, // None = file did not exist
    pub after: Option<Vec<u8>>,  // None = file was deleted
}

pub struct TurnSnapshot {
    pub turn: u32,
    pub session_id: String,
    pub created_at: String,
    pub files: Vec<FileSnapshot>,
}
```

- Files larger than 2 MiB are recorded as `{ "skipped": true, "reason": "too_large" }`
  in a `meta` field; undo refuses that file with a clear message.
- Binary files are stored as-is (bytes), not lossily converted.
- Mutating tools: `write_file`, `edit_file`, and any future file tool. Shell
  commands may change arbitrary files; only record files the CLI itself wrote.
  Shell mutations are marked `"shell": true` on the turn so `/undo` warns.

## Storage

```
.vibe/snapshots/<session>/<turn>.json    # manifest + inline base64 blobs
```

Cap: keep the 50 most recent turns per session; prune older ones on save.
Config `.vibe/config.json`:

```json
{ "snapshots": { "enabled": true, "max_turns": 50 } }
```

## Commands

- `/diff` shows a unified diff of the last turn (write a small line-based diff;
  no new dependency), capped at 400 lines with a truncation marker.
- `/undo` reverts the last turn, prints the list of restored files, and asks for
  confirmation first (`y/n`).
- `/redo` re-applies the last undone turn when no new turn has happened since.
- `/revert <turn>` reverts every turn from `<turn>` to the current one.
- `/snapshots` lists recorded turns with file counts.

## Safety rules

- Undo must refuse when a file changed on disk after the snapshot; print the
  conflicting paths and require `--force` equivalent (`/undo force`).
- Never delete a directory; only restore or remove individual files, and remove
  an empty parent directory only if it was created by the turn.
- Paths resolve through `tools::resolve`; anything escaping the project root is
  refused.

## Files to create / change

- `src/snapshot.rs`: `SnapshotStore`, `capture_before(path)`, `record_after(path)`,
  `commit_turn`, `undo_last`, `redo_last`, `revert_to`, `diff_last`.
- `src/tools.rs`: introduce `ToolContext { root, snapshots, permissions }` and
  route `write_file`/`edit_file` through it.
- `src/app.rs`: increment `turn`, commit snapshot on `AgentDone`.
- `src/ui.rs`: show `turn N` in the status pane.
- `.gitignore`: ignore `.vibe/snapshots/`.

## Acceptance criteria

- [ ] Editing a file then `/undo` restores the exact previous bytes.
- [ ] Creating a new file then `/undo` removes it.
- [ ] `/undo` on a file modified outside the CLI refuses without `force`.
- [ ] `/diff` shows added and removed lines for the last turn.
- [ ] `/redo` restores the undone change.
- [ ] Binary files round-trip byte-for-byte.
- [ ] Pruning keeps at most `max_turns` manifests.

## Tests

- `snapshot::tests::restore_exact_bytes`
- `snapshot::tests::undo_removes_created_file`
- `snapshot::tests::refuses_external_modification`
- `snapshot::tests::redo_after_undo`
- `snapshot::tests::prunes_old_turns`
- `snapshot::tests::diff_contains_markers`

## Out of scope

- Git-based snapshots.
- Snapshots for files changed by shell commands.
