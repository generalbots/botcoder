# Reload configuration without restarting

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 01, 02, 15, 16, 17

## Problem

Providers, MCP servers, plugins, skills, commands and themes are read once at
startup. Changing any file requires quitting and relaunching, which loses the
session view.

## Goal

Watch the `.vibe/` directory and reload components on change, with validation and
rollback when a new configuration is invalid.

## Watched files

```
.vibe/providers.json
.vibe/config.json
.vibe/mcp.json
.vibe/plugins.json
.vibe/lsp.json
.vibe/agents/*.md
.vibe/skills/**/SKILL.md
.vibe/commands/*.md
.vibe/browser.json
```

- Poll modification times every 2 seconds on a background task; do not add a
  filesystem-watch dependency.
- Debounce bursts: reload at most once per second.
- Also support `/reload` to force a full reload.

## Reload semantics

| Component | On valid change | On invalid change |
|---|---|---|
| providers | swap registry, keep active if it still exists | keep old, show error |
| config | apply mutable fields (theme, permissions, verify) | keep old, show error |
| MCP | restart changed servers, keep unchanged ones | keep old, show error |
| plugins | restart changed plugins | keep old, show error |
| skills/commands/agents | rebuild indexes | keep old, show error |
| theme | re-render immediately | keep old |

Rules:

- Never interrupt an in-flight turn. Queue the reload until the turn ends;
  `/reload` during a turn reports `queued`.
- A reload must not lose the current session or message history.
- Invalid JSON must produce one conversation line: `reload failed: <file>: <reason>`
  and leave the previous configuration active.
- Secrets are never echoed in reload errors.

## Files to create / change

- `src/reload.rs`: watcher loop, component registry, apply/rollback.
- `src/app.rs`: own reloadable components behind handles; `/reload`.
- `src/lib.rs`: start the watcher only in TUI and `serve` modes.
- `src/config.rs`: expose a validating `load_from(path)` separate from `load()`.

## Acceptance criteria

- [ ] Editing `providers.json` adds a provider without a restart.
- [ ] An invalid edit keeps the old providers and shows one error line.
- [ ] Adding a skill file makes it appear after reload.
- [ ] Editing a command file changes the expansion on the next use.
- [ ] Reload during a turn waits until the turn completes.
- [ ] `/reload` forces a reload even when mtimes are unchanged.
- [ ] No reload path panics.

## Tests

- `reload::tests::detects_mtime_change`
- `reload::tests::invalid_json_keeps_previous`
- `reload::tests::debounces_bursts`
- `reload::tests::queues_during_turn`
- `reload::tests::force_reload_ignores_mtime`

## Out of scope

- Reloading `providers.json` from a remote URL.
- Hot-swapping the binary.
