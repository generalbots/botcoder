# Persist sessions and support resume

**Product:** General Bots Vibe CLI
**Priority:** P0
**Type:** feature
**Depends on:** 01 (config directory)

## Problem

Conversation history lives only in memory. Quitting loses everything, and there is
no way to list or resume earlier work.

## Goal

Persist every session to disk, list them, resume them, and delete them. No
database dependency: use newline-delimited JSON with atomic writes.

## Storage layout

```
.vibe/sessions/<uuid>.json      # full session document, pretty JSON
.vibe/sessions/index.json       # optional cache; must be rebuildable
```

A session document:

```json
{
  "schema": 1,
  "id": "2f1c...",
  "created_at": "2026-12-02T15:00:00Z",
  "updated_at": "2026-12-02T15:10:00Z",
  "title": "fix flaky test",
  "provider": "default",
  "model": "gpt-4o",
  "project_root": "/abs/path",
  "messages": [ { "role": "user", "content": "..." } ],
  "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
}
```

- `schema` must be checked; unknown versions are refused with a clear message.
- Reuse `crate::llm::Message`; it already derives `Serialize`/`Deserialize`.
- IDs: 32 hex chars. Without adding a dependency, derive from
  `SystemTime::now().duration_since(UNIX_EPOCH).as_nanos()` plus a process-local
  atomic counter, hashed with the standard library's `DefaultHasher`. Collisions
  must be checked against existing files and retried.

## Atomic writes

Write to `<id>.json.tmp` in the same directory, `sync_all`, then `rename`.
Never leave a partially written session. On read, skip corrupt files with a
warning; one bad file must not break `--list-sessions`.

## Autosave

Save after every completed turn, that is when the agent sends its final
`History` event, and on graceful quit. Save must never block the render thread:
perform it inside the existing background task or `spawn_blocking`.

## Commands and flags

- `vibe --list-sessions` prints a table: id (first 8), updated, model, title.
- `vibe --resume` resumes the most recently updated session.
- `vibe --resume <id-prefix>` resumes the unique session matching the prefix;
  ambiguous prefixes list candidates and exit 2.
- TUI: `/sessions` lists, `/resume <id>`, `/new`, `/rename <title>`,
  `/delete <id>` (asks for confirmation).
- `/session` shows id, path, message count, token usage.

## Files to create / change

- `src/session.rs`: `Session`, `SessionStore` with
  `new(dir)`, `save(&Session)`, `load(id)`, `list() -> Vec<SessionMeta>`,
  `delete(id)`, `latest()`.
- `src/config.rs`: `sessions_dir()` returning `.vibe/sessions`.
- `src/app.rs`: hold `session: Session`, update `updated_at` and `usage` on each
  turn, call `save` on `AgentDone`.
- `src/tui.rs`: route new commands.
- `.gitignore`: ignore `.vibe/sessions/`.

## Title generation

If `title` is empty after the first user message, set it to the first 60
characters of that message, collapsed whitespace. Do not call a model for this.

## Acceptance criteria

- [ ] Starting the CLI creates a session only after the first user message.
- [ ] Quitting and running `vibe --resume` restores messages and model.
- [ ] `--list-sessions` works with zero, one and many sessions.
- [ ] A corrupt session file is skipped and reported, not fatal.
- [ ] Deleting a session removes its file.
- [ ] Two sessions created in the same second get different ids.
- [ ] `cargo test` passes.

## Tests

- `session::tests::roundtrip_save_load`
- `session::tests::ids_are_unique_in_a_burst`
- `session::tests::corrupt_file_is_skipped`
- `session::tests::atomic_write_leaves_no_tmp`
- `session::tests::prefix_resolution_detects_ambiguity`

## Out of scope

- Sharing sessions over the network.
- Encrypting session files.
