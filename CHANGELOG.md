# Changelog

## [0.3.0] - 2026-12-03

Offline implementation of the full modernization backlog.

### Added

- CLI: `vibe` binary with `--project`, `--provider`, `--model`, `--plan`,
  `--resume`, `--list-sessions`, `--read-only`, `--yes`, `--no-format`,
  `--no-snapshots`, `--serve`, `--host`, `--port`, `--token`, `--allow-remote`,
  `run`, `automate`, `daemon`, `--version`, `--help`.
- Sessions persisted under `.vibe/sessions` with atomic writes and resume.
- File snapshots per turn, `/undo`, `/diff`, `/snapshots`.
- Permission engine with per-call approval modal, session "always", deny/allow
  rules, plan mode, read-only enforcement, redacted audit log and `--json-events`.
- Model Context Protocol client (stdio and HTTP) with namespaced tools.
- External-process plugin system with manifests, tools, hooks, stderr ring
  buffer, timeout kill, one restart then disable, and `/plugins tools|logs|reload`.
- Skills (`load_skill`), user commands, and subagents (`delegate`, `/agent`).
- Language-server diagnostics after edits, formatter hooks, test runner with
  `after_edit` and `before_done` verification, git tools, web search/fetch, and
  browser driver integration.
- Context estimation and compaction with a model summary and a safe fallback;
  `/context`.
- Unconditional whole-file reads; never truncated, with an explicit error only
  when a file exceeds the configurable `read.max_bytes` safety ceiling.
- Independent read-only tool calls run concurrently with `/parallel on|off|max
  <1-8>` and a status-pane indicator; mutations remain ordered. Detached
  background commands return a pid and a log path under `.vibe/logs/`.
- `AGENTS.md`: offline-first issue, security, testing and release rules.
- Built-in `/connect` provider presets (free/keyless and key-based) with one-step
  key paste, `.vibe/providers.json` persistence and `/connect disconnect`.
- Free model catalog entries for the keyless Kilo route and TokenRouter route;
  live-provider smoke tests are ignored by default (`tests/live_providers.rs`).
- CI matrix for Linux, macOS and Windows; cargo-deny/cargo-audit, full-history
  secret scan, SBOM, dependency review and CodeQL workflows; Dependabot groups.
- `SECURITY.md`, `deny.toml`, `.gitleaks.toml` and an MIT `LICENSE`.
- Cross-platform shell execution (`cmd` on Windows, `sh` elsewhere) and
  `run_code` mapping shell snippets to batch on Windows.
- Offline release smoke: archive packaging, checksum verification, local mirror
  install and tamper rejection; `VIBE_BASE_URL` supports a local download mirror.
- Model catalog with capabilities and costs; `/models`.
- Attachments and image input for both provider protocols; `/attach`.
- Theme presets/custom colours and configurable keybindings.
- Hot reload of skills, commands, agents, theme and keybindings; `/reload`.
- Cost-aware routing and a daily usage ledger; `/usage`.
- HTTP API with bearer auth, sessions, models, tools, SSE deltas plus
  `tool_start`/`tool_end` events, busy 409 guard and a bundled PWA.
- `run` mission mode with a judge loop; `automate` jobs and `daemon`.
- TypeScript and Python SDK clients plus `scripts/gen_sdk.py`.
- Release packaging scripts and a tag-driven workflow.
- Desktop launcher (`desktop/`).

### Changed

- Configuration resolves `.vibe/` first, then legacy files, then `VIBE_*` and
  legacy environment variables.
- Layered configuration: defaults → user → team profile → project.
- Version bumped to 0.3.0.

### Fixed

- Tools run in the configured project root, never a hardcoded directory.
- Commands have timeouts; tools never panic on malformed input.
- Edits refuse ambiguous matches; snapshots detect external modification.
- Attachments are not persisted with their payloads.

## [0.2.0] - 2026-12-02

- Multi-provider streaming provider layer, native tool calling, safe tools,
  sessions groundwork, TUI panes, tests and documentation.
