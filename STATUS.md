# Implementation status

Every backlog issue (01–28 in `issues/`) has offline code in this repository.
External tools (language servers, browser drivers, release runners) are exercised
through fixtures or documented smoke steps because they are not installed here.

| Issue | Status | Where | Evidence |
|---|---|---|---|
| 01 rebrand | done | `src/cli.rs`, `src/config.rs`, `src/bin/botcoder.rs` | `cargo test cli`, `vibe --version` |
| 02 MCP client | done | `src/mcp.rs` | `tests/mcp.rs` (stdio fixture) |
| 03 sessions | done | `src/session.rs` | unit tests + `/sessions` |
| 04 snapshots/undo | done | `src/snapshot.rs` | unit tests + `/undo`, `/diff` |
| 05 permissions | done | `src/permissions.rs`, `src/approval.rs` | modal, session "always", audit log, `tests/audit.rs` |
| 06 LSP | done | `src/lsp.rs`, `src/tools.rs` | edit hook + `tests/lsp.rs` (mock server) + `edit_reports_diagnostics_from_configured_lsp` |
| 07 formatters | done | `src/format.rs` | unit tests + edit hook |
| 08 subagents | done | `src/subagents.rs` | unit tests + `delegate` tool + `/agent` |
| 09 plan/build | done | `src/mode.rs` | unit tests + tool enforcement |
| 10 compaction | done | `src/compaction.rs` | model summary + fallback, auto compaction |
| 11 web search | done | `src/websearch.rs` | unit tests + `web_search`/`fetch_url` |
| 12 attachments | done | `src/attach.rs`, `src/llm/*` | unit tests + `/attach` |
| 13 HTTP API + UI | done | `src/server.rs`, `src/web/` | `tests/server.rs` incl. SSE tool events |
| 14 model catalog | done | `src/llm/catalog.rs`, `catalog.json` | unit tests + `/models` |
| 15 plugins | done | `src/plugins.rs` | `tests/plugins.rs` (manifest/call, stderr log, timeout kill + disable), `/plugins tools|logs|reload` |
| 16 skills | done | `src/skills.rs` | unit tests + `load_skill` |
| 17 custom commands | done | `src/commands.rs` | unit tests + `/commands` |
| 18 mission/automation | done | `mission.rs`, `automation.rs`, `headless.rs` | unit tests + `vibe run/automate/daemon` |
| 19 test runner | done | `src/testrunner.rs` | `run_tests`, `after_edit`, `before_done` |
| 20 git | done | `src/git.rs` | integration tests + git tools |
| 21 themes/keybinds | done | `src/theme.rs`, `src/keybind.rs` | unit tests + `/theme` |
| 22 browser | done | `src/browser.rs` | `tests/browser.rs` (driver fixture) |
| 23 desktop/mobile | done | `desktop/`, `src/web/manifest.json` | build + smoke checklist |
| 24 packaging | done | `scripts/install.*`, `.github/workflows/release.yml` | `bash -n`, workflow |
| 25 hot reload | done | `src/reload.rs` + watcher | unit tests + `/reload` |
| 26 routing/quota | done | `src/routing.rs`, `src/usage.rs` | unit tests + auto mode |
| 27 SDK | done | `scripts/gen_sdk.py`, `sdk/` | generator check, Python tests, TS SSE test + live create/list |
| 28 team profiles | done | `src/team.rs` + config layering | unit tests |

## Pre-existing repository issues (1–7)

These were opened before the modernization backlog. They are implemented offline;
no duplicate issues were filed.

| Issue | Status | Where | Evidence |
|---|---|---|---|
| 1 tool surface | done | `src/tools.rs` | `find_path`, `grep`, `list_directory`, `fetch`, `now`, `open`, `thinking`; `find_path_grep_and_alias_work`, `now_thinking_and_parallel_classification` |
| 2 full file reads | done | `src/tools.rs` | unconditional whole-file reads; never truncates, explicit error above `read.max_bytes` (64 MiB default); `reads_entire_file_and_rejects_oversized_instead_of_truncating` |
| 3 parallel / background work | done | `src/app.rs`, `src/server.rs`, `src/tools.rs`, `src/ui.rs` | `/parallel on|off|max <1-8>` control + status line, read-only batches via `join_all`, detached commands with pid/log; `parallel_command_controls_max_concurrency`, `read_only_tool_batch_runs_together`, `background_command_reports_pid` |
| 4 helper runners | done | `src/tools.rs` | `run_code` for Python, Node and shell; `run_code_executes_shell_and_rejects_unknown_language` |
| 5 generic providers | done | `src/llm/` | `LLMProvider` trait, OpenAI-compatible and native protocol providers |
| 6 async event loop + commands | done | `src/tui.rs`, `src/app.rs` | tokio loop, `/model`, `/add`, `/clear`, `/quit` |
| 7 multipane TUI | done | `src/ui.rs` | chat, context, tool/status panes and persistent input |

## Acceptance audit

Every checkbox in `issues/01`–`issues/28` (191 criteria) and the body of the
pre-existing issues 1–7 was reviewed against code, tests, and command output.
All criteria have offline code; runtime-only evidence gaps are listed below the
table.

| Issue | Criteria | Audit result |
|---|---|---|
| 01 rebrand | 7 | pass: both bins build, version/help/unknown-exit verified |
| 02 MCP | 6 | pass: fixture manifest/call/error, timeout path |
| 03 sessions | 7 | pass: save/resume/list/corrupt/atomic tests |
| 04 snapshots | 7 | pass: undo/redo/diff/external-modification tests |
| 05 permissions | 7 | pass: deny/allow/read-only/yes/always audit tests |
| 06 LSP | 5 | pass: fixture server + edit-hook diagnostic test |
| 07 formatters | 6 | pass: once/disabled/failure/no-rule tests |
| 08 subagents | 6 | pass: parse/allowlist/clamp tests; simultaneous queue by design |
| 09 plan/build | 6 | pass: tool-layer denial + `/build confirm` test |
| 10 compaction | 6 | pass: estimate/cut/summary/fallback tests |
| 11 web search | 7 | pass: mock shape, clamp, SSRF rejection tests |
| 12 attachments | 7 | pass: text/image/data-URL/size tests |
| 13 HTTP API | 8 | pass: auth/CRUD/409/SSE tool events; PWA routes smoke-tested |
| 14 catalog | 7 | pass: parse/override/unknown/cost tests; free Kilo/TokenRouter routes catalogued |
| 15 plugins | 7 | pass: call/error/timeout/restart-disable/hooks/log/env fixtures |
| 16 skills | 7 | pass: discovery/frontmatter/duplicate/size tests |
| 17 commands | 7 | pass: expansion/quotes/arguments/collision tests |
| 18 mission/automation | 8 | pass: judge/max-turns/cron/interval/store tests; daemon start smoke |
| 19 test runner | 7 | pass: detection/failure/timeout/after-edit/before-done tests |
| 20 git | 8 | pass: temp-repo status/diff/stage/commit/PR tests |
| 21 themes/keybinds | 7 | pass: theme/keybind/conflict tests; no hardcoded colours in `ui.rs` |
| 22 browser | 7 | pass: fixture driver, host allowlist, screenshot confinement tests |
| 23 desktop/mobile | 6 | pass: desktop builds; launcher `--help` smoke; GUI/browser install needs display |
| 24 packaging | 7 | pass: release archive built, checksum verified, local-mirror install + tamper rejection |
| 25 hot reload | 7 | pass: mtime/force/track tests + reload commands |
| 26 routing/quota | 7 | pass: cheapest/unknown/budget/fallback/quota tests |
| 27 SDK | 7 | pass: generator check, Python tests, TS SSE + live create/list |
| 28 team profiles | 7 | pass: merge/append/null/checksum/provenance tests |
| pre-existing 1 | list | pass: new tool surface + tests |
| pre-existing 2 | body | pass: unconditional full reads + oversized-error test |
| pre-existing 3 | body | pass: `/parallel` control, batching, background pid/log |
| pre-existing 4 | body | pass: `run_code` Python/Node/shell + test |
| pre-existing 5 | body | pass: generic provider trait and multiple protocols |
| pre-existing 6 | body | pass: async loop and slash commands |
| pre-existing 7 | body | pass: multipane TUI build/smoke |

Runtime-only evidence gaps (not code gaps):

- Real language-server and browser-driver binaries are not installed; protocol
  clients are covered by fixtures.
- The PWA routes and desktop launcher were smoke-tested, but installing the PWA
  in a browser and opening the GUI need a display/browser session.
- Release artifacts were built and installed from a local mirror; code signing
  and notarization remain release-pipeline work.



## Configuration files

```
.vibe/providers.json   providers (or ./providers.json)
.vibe/config.json      settings, permissions, formatters, theme, keybinds, ...
.vibe/mcp.json         MCP servers
.vibe/plugins.json     external plugins
.vibe/browser.json     browser driver
.vibe/agents/*.md      subagent definitions
.vibe/skills/**/SKILL.md
.vibe/commands/*.md
.vibe/sessions/        saved sessions
.vibe/snapshots/       per-turn file snapshots
.vibe/plans/           plan-mode artefacts
.vibe/screenshots/     browser screenshots
.vibe/logs/            automation logs
.vibe/usage.jsonl      usage ledger
.vibe/audit.jsonl      permission audit trail
```

## Verification

```bash
cargo test
python3 scripts/gen_sdk.py --check
PYTHONPATH=sdk/python python3 -m unittest discover -s sdk/python/tests
node --experimental-strip-types sdk/typescript/test/client.test.mjs
cargo build --manifest-path desktop/Cargo.toml
```

Last full run: **205 tests passed** (189 library + 1 audit + 2 browser +
2 LSP + 2 MCP + 4 plugins + 3 server + 2 streaming), plus the TypeScript SSE
test, a live TypeScript create/list check against `vibe serve`, and ignored
live-provider checks for the keyless Kilo route, TokenRouter and the configured
local provider. `cargo fmt --check` and `cargo check --all-targets` are clean.
Clippy is not installed in this toolchain.

## Live provider checks

`tests/live_providers.rs` is ignored by default so CI stays offline. It was run
manually on 2026-12-03:

```bash
cargo test --test live_providers kilo_free -- --ignored --nocapture
cargo test --test live_providers tokenrouter -- --ignored --nocapture
```

Both returned `ok`. Kilo used the keyless free route
(`https://api.kilo.ai/api/gateway`, model `kilo-auto/free`); TokenRouter used an
environment key and the configured free model. The key is not stored in the
repository.

A third ignored test, `configured_provider_answers_from_local_config`, loaded
the active provider from `.vibe/providers.json` and answered through it. That
local file is git-ignored and mode `0600`; it is not part of the committed tree.

## CI and security
- `.github/workflows/ci.yml`: formatting, checks, tests, both binaries, desktop
  launcher, SDK/Python/TypeScript and installer syntax on Ubuntu; cross-platform
  check/test/build on Ubuntu, macOS and Windows; cargo-deny + cargo-audit.
- `.github/workflows/security.yml`: full-history secret scan (gitleaks pinned by
  version and SHA-256), SPDX SBOM artifact, dependency review on pull requests.
- `.github/workflows/codeql.yml`: Rust CodeQL scan.
- `.github/dependabot.yml`: grouped weekly Cargo and GitHub Actions updates.
- `deny.toml`, `.gitleaks.toml`, `SECURITY.md` and `LICENSE` are checked in.

Release smoke executed locally (2026-12-03):

```bash
cargo build --release --locked
# package vibe + README + LICENSE + providers.example.json + .env.example
sha256sum -c SHA256SUMS
VIBE_BASE_URL=http://127.0.0.1:19001 scripts/install.sh --version 0.3.0 --dir /tmp/opencode/vibe-install
# tampered archive -> exit 1, "checksum mismatch"
```

## Offline limitations

These are deliberate scope boundaries, not missing modules:

- Language servers, browser drivers and release runners are external binaries.
  Protocol clients are covered by Python fixtures; the binaries themselves are
  not installed in this environment.
