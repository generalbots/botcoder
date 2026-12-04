# AGENTS.md — General Bots Vibe CLI

**Goal:** process every open issue **offline first**, implement real code and tests in this repository, verify with local evidence, and only then publish or close anything. Do not wait on GitHub, a model provider, or an external service to keep working. Loop until there are no actionable issues left or a genuine blocker is reached.

**Product:** **General Bots Vibe CLI** — the `vibe` binary (with a `botcoder` compatibility alias) in this single Rust crate.

**Operating model:** read the issue, implement it offline, add evidence, run the full local gate, update status, and move to the next issue. Never mark work done because code “looks right”. Never claim a test passed without command output.

---

## 1. Non-Negotiable Rules

| Rule | Directive |
|------|-----------|
| **Language** | 🌐 Always respond in English, directly and concisely. |
| **Product name** | Use **General Bots Vibe CLI** and the `vibe` binary. Never rename the product or the binary without explicit approval. |
| **No competitor names** | Never mention competitor product names in issues, docs, commit messages, tests, or output. Describe protocols and behaviour instead. |
| **Branches** | ❌ Never change git branches without explicit user approval. |
| **Commits / pushes** | ❌ Never commit, amend, rebase, tag, or push without explicit user approval. Leave work in the working tree. |
| **Issue filing** | ❌ Never publish issues or comments without checking for duplicates and without credentials. Offline specs live in `issues/`. |
| **Secrets** | ❌ Never put tokens, keys, passwords, internal addresses, or `.env` contents in source, docs, tests, logs, or chat. Use env vars and `/tmp/` only. |
| **Temp files** | Put screenshots, logs, scratch scripts and fixtures in `/tmp/opencode/` (or `/tmp/`), never in the repo root. |
| **Backups** | ❌ Never create `.bak`, `.old`, `*.orig`, or backup directories in the repo. |
| **Generated noise** | ❌ Never commit `target/`, `.vibe/`, `providers.json`, editor state, or generated SDK output unless the generator check says it is current. |
| **Dependencies** | Prefer the standard library. New heavy dependencies need a clear offline justification and user approval. |
| **File scope** | Keep new modules under ~450 lines and split before ~350. Existing large modules may be split when touched substantially; do not keep growing them without a plan. |
| **Plans** | Plans and backlogs belong in `issues/` or GitHub issues, not in new root-level planning documents. `STATUS.md` is an evidence ledger, not a roadmap. |
| **Docs** | Update `README.md`, `CHANGELOG.md`, `STATUS.md`, and `.env.example` when behaviour changes. Do not create extra `.md` files without a reason. |
| **Evidence** | Every completed item needs command output, a test name, a file:line reference, or a fixture result. “Should work” is not evidence. |
| **No fabricated services** | ❌ Never claim an external service, language server, browser driver, release runner, or GitHub API was exercised when it was mocked or unavailable. Say so. |

---

## 2. Offline-First Issue Loop

The loop never blocks on compilation, network access, or a remote agent.

```
1. Read the next actionable issue (GitHub or issues/*.md).
2. Reproduce or restate the acceptance criteria as a checklist.
3. Find the smallest set of modules that can satisfy it.
4. Implement code and tests offline.
5. Run the focused tests, then the full local gate.
6. Record per-criterion evidence.
7. Update STATUS.md / CHANGELOG.md if behaviour changed.
8. Move to the next issue. Only stop for a real blocker.
```

### Batch rules

| Item | Rule |
|------|------|
| **Parallelism** | Fan out only when work is genuinely disjoint (different modules and files). Never run two agents on the same file or module. |
| **Agents per batch** | Keep the active batch small enough to review: typically 2–4. The driver owns integration and verification. |
| **One issue per agent** | Never assign two issues to one agent or two agents to one issue. |
| **No commits from agents** | Agents leave edits in the working tree. The driver verifies and asks before committing. |
| **Compilation** | One build/test process at a time per workspace. Do not launch overlapping `cargo` commands against the same `target/`. |
| **Background work** | Long builds may run in the background with output in `/tmp/opencode/`; keep doing non-overlapping analysis or edits while they run. |
| **Never poll** | Do not sleep-loop or repeatedly check a background job. Read the log when you have other work ready. |
| **Driver verification** | The driver re-runs the focused tests and inspects the diff before accepting an agent result. |

### Issue agent prompt template

```
Read AGENTS.md. You own issue <N> "<title>".
- Implement it offline in /home/rodriguez/src/botcoder.
- Touch only <owned area>; another agent owns everything else.
- Add focused tests and offline fixtures.
- Do NOT commit, push, change branches, file issues, or call external services.
- Do NOT touch secrets, .env, providers.json, or .vibe/.
- Run: cargo fmt, the focused tests, then cargo check --all-targets.
- Report: root cause, changed paths, test names, command output, and any remaining blocker.
```

### Driver checklist

- [ ] Acceptance criteria copied into the task and checked one by one
- [ ] Code and tests are in the working tree, not committed
- [ ] Focused tests pass
- [ ] `cargo fmt --check` passes
- [ ] `cargo check --all-targets` is clean
- [ ] Full `cargo test` passes
- [ ] SDK, Python, install, and desktop checks pass when touched
- [ ] `STATUS.md` evidence updated
- [ ] No secrets, temp files, or generated noise added to the repo
- [ ] Next issue selected

---

## 3. GitHub Issue Rules

- The canonical repo is `generalbots/botcoder`.
- Check for duplicates before filing. The pre-existing issues 1–7 cover:
  - 1: tool/command surface (`diagnostics`, `fetch`, `find_path`, `grep`,
    `list_directory`, `now`, `open`, `read_file`, `thinking`)
  - 2: read full file contents rather than truncating
  - 3: parallel tool execution and background work
  - 4: helper runners for Python, Node and shell snippets
  - 5: generic provider trait and multi-model support
  - 6: async event loop and slash-command parser
  - 7: multipane TUI skeleton
- Do not file a new issue that merely restates one of these. Extend the existing
  issue or implement it offline.
- Filing requires credentials. If `gh` or `GITHUB_TOKEN` is unavailable:
  - Keep the issue markdown in `issues/`.
  - Use `python3 scripts/file_issues.py` after a token is provided.
  - State clearly that filing is blocked; do not pretend it happened.
- When commenting or closing, include per-criterion evidence and the exact
  commands or fixture paths used.
- Never close an issue because “the code exists”. Close only when the acceptance
  checklist is evidenced.

---

## 4. Architecture and Ownership

This repository is intentionally a **single Rust crate** with focused modules.

| Area | Modules |
|------|---------|
| CLI and startup | `src/lib.rs`, `src/cli.rs`, `src/main.rs`, `src/bin/botcoder.rs` |
| TUI and rendering | `src/tui.rs`, `src/ui.rs`, `src/theme.rs`, `src/keybind.rs` |
| App state and agent loop | `src/app.rs`, `src/prompt.rs` |
| Providers and messages | `src/llm/mod.rs`, `src/llm/openai.rs`, `src/llm/anthropic.rs`, `src/llm/catalog.rs` |
| Tools and permissions | `src/tools.rs`, `src/permissions.rs`, `src/approval.rs` |
| Sessions and snapshots | `src/session.rs`, `src/snapshot.rs` |
| Context and routing | `src/compaction.rs`, `src/routing.rs`, `src/usage.rs` |
| Integrations | `src/mcp.rs`, `src/plugins.rs`, `src/lsp.rs`, `src/browser.rs`, `src/websearch.rs`, `src/git.rs`, `src/testrunner.rs`, `src/format.rs` |
| Extensibility | `src/skills.rs`, `src/commands.rs`, `src/subagents.rs`, `src/attach.rs` |
| HTTP and automation | `src/server.rs`, `src/headless.rs`, `src/mission.rs`, `src/automation.rs` |
| Configuration and reload | `src/config.rs`, `src/team.rs`, `src/reload.rs` |

### Design rules

- Keep the crate buildable at every step.
- Prefer small, synchronous helpers for pure logic and async only for I/O.
- Every runtime integration must have an offline path: fixture, mock, or clearly
  documented boundary.
- Do not add a second binary for a feature that belongs in `vibe`.
- Preserve the `botcoder` compatibility alias.
- Public behaviour belongs in `README.md`; historical changes in `CHANGELOG.md`;
  per-issue evidence in `STATUS.md`.
- The HTTP API shape is documented by `openapi.json` and generated SDKs.
- Do not put provider-specific wire logic outside `src/llm/`.

---

## 5. CLI Surface and Configuration

Primary commands and flags live in `src/cli.rs` and must stay documented in
`--help` and `README.md`:

```
vibe [OPTIONS]
  --project, --provider, --model, --plan, --resume, --list-sessions
  --read-only, --yes, --json-events, --no-format, --no-snapshots
  --serve, --host, --port, --token, --allow-remote
  run --goal, --max-turns, --judge-model
  automate list|add|remove|run, daemon
  config layers|explain|validate
  --version, --help
```

### Paths

```
.vibe/providers.json      provider configuration
.vibe/config.json         settings, permissions, formatters, theme, keybinds
.vibe/mcp.json            MCP servers
.vibe/plugins.json        external plugins
.vibe/browser.json        browser driver
.vibe/sessions/           saved sessions
.vibe/snapshots/          per-turn file snapshots
.vibe/plans/              plan artefacts
.vibe/audit.jsonl         permission audit trail
.vibe/logs/               automation logs
.vibe/usage.jsonl         usage ledger
```

### Environment

- `VIBE_*` variables are preferred; legacy fallbacks are allowed for migration.
- Never print expanded provider URLs, keys, or tokens.
- `providers.json` and `.vibe/` are git-ignored.
- Configuration must remain layered: defaults → user → team profile → project,
  with project values winning.

---

## 6. Security Directives

These are blocking rules, not suggestions.

### 6.1 Project-root confinement

- Every path tool (`read_file`, `write_file`, `edit_file`, `list_files`,
  `find_path`, `grep`, `run_code`, `open`) resolves inside the project root.
- Reject `..` escapes, absolute paths outside the root, and symlink tricks.
- Deny sensitive files by default: `.env`, `*.pem`, `*.key`, `.git/**`.
- Never read or write `.vibe` through a generic path tool when a dedicated
  helper exists.

### 6.2 Permissions

- Every side-effecting tool goes through `ToolContext::gate` before acting.
- Categories: `read`, `edit`, `shell`, `network`, `browser`.
- Decision order: deny → allow → category default → ask.
- `Ask` opens the per-call TUI modal. `y` allows once, `a` allows for the
  session in memory, `n`/`Esc` denies.
- `--yes` turns asks into allows but never overrides deny.
- `--read-only` denies edit, shell, network and browser.
- `--json-events` never prompts; asks become deny and a JSON event is emitted
  when stdout is not a terminal.
- Denied tools return `ok: false`; the agent loop must continue.
- Append one audit line per gate to `.vibe/audit.jsonl`; redact values that look
  like tokens, keys, secrets, or passwords.
- Never write the “always allow” set to disk.

### 6.3 Commands and code execution

- Shell commands are permission-gated, run in the project root, use a timeout,
  and never inherit stdin.
- `run_code` is shell-gated, writes its snippet under `.vibe/run/`, and supports
  only Python, Node and shell.
- Background processes, if added, must be explicit, permission-gated, and must
  not be silently orphaned without a documented way to stop them.
- `open` is browser-gated. Prefer the configured browser driver; fall back to a
  local OS handler only when no driver exists.

### 6.4 Secrets and errors

- Never log full file contents, provider keys, tokens, or environment values.
- Audit summaries contain paths and commands only, after redaction.
- HTTP errors use `{"error":{"code":"...","message":"..."}}` and never leak
  secrets or arbitrary file contents.
- Provider keys live in environment variables or git-ignored configuration.

### 6.5 HTTP server

- Bearer authentication is required for every `/api/*` route except `/health`.
- Bind to loopback by default. Refuse non-loopback binds without
  `--allow-remote`.
- Enforce one in-flight turn per session; second requests return `409`.
- SSE events are `delta`, `tool_start`, `tool_end`, `done`, and `error`.
- Never serve a complete page from the API layer when the bundled PWA owns it.
- Escape or JSON-encode all user-visible output.

### 6.6 No panics in production

Outside `#[cfg(test)]`:

- No `unwrap()`, `expect()`, `panic!()`, `todo!()`, or `unimplemented!()`.
- Propagate errors with `Result` or handle them with a logged fallback.
- No `#[allow(...)]` to hide a lint; fix the code.
- No unused imports, dead code, or `_`-prefixed variables used to silence
  warnings.
- No commented-out code; delete or fix it.

---

## 7. Rust Code Patterns

- Edition 2021; keep `rust-toolchain.toml` authoritative.
- Prefer `Self` over repeating the type name.
- Derive `PartialEq, Eq` when a type is compared.
- Use inline format arguments: `format!("{name}")`, not `format!("{}", name)`.
- Combine identical match arms.
- Prefer `if let`/`match` with explicit error paths over silent fallbacks.
- Keep public APIs documented; keep private helpers close to their only caller.
- Avoid blocking the async runtime on large synchronous work; use bounded reads
  and explicit timeouts.
- Do not swallow errors silently. Log or surface them, then continue safely.
- Keep tests deterministic and offline. No sleeps unless testing a timeout.
- Fixtures belong in `tests/fixtures/`; temporary output belongs in `/tmp/`.

### Tool surface

Built-in tools must remain discoverable through `ToolContext::available_definitions`:

```
read_file, write_file, edit_file
list_files, list_directory, find_path, grep
execute_command, run_code
save_plan
diagnostics, fetch_url, fetch, web_search
run_tests
git_status, git_diff, git_log, git_stage, git_commit, git_branch, git_pr
browser, open
delegate
load_skill
now, thinking
```

- Aliases (`list_directory`, `fetch`) must behave identically to their primary.
- Tools with no side effects (`now`, `thinking`, `find_path`, `grep`) still
  respect read permissions.
- Parallel-safe tools are read-only and independent. Mutation tools run in
  order. Never parallelise writes to the same file.

---

## 8. Testing and Evidence

### Local gate

Run from `/home/rodriguez/src/botcoder`:

```bash
cargo fmt
cargo fmt --check
cargo check --all-targets
cargo test
python3 scripts/gen_sdk.py --check
PYTHONPATH=sdk/python python3 -m unittest discover -s sdk/python/tests
bash -n scripts/install.sh
cargo build --manifest-path desktop/Cargo.toml
```

Optional TUI smoke (no provider required):

```bash
printf 'q' | timeout 25 script -qec "./target/debug/vibe --yes" /dev/null
```

### Rules

- Unit tests live beside the module under `#[cfg(test)]`.
- Integration tests live in `tests/` and use local fixtures only.
- Mock HTTP servers, MCP stdio servers, browser drivers and LSP servers are
  preferred over requiring external binaries.
- Every bug fix gets a regression test.
- Do not weaken a test to make it pass.
- Do not mark a task complete if a test was skipped; say which one and why.
- Record the exact test names and the final pass count in `STATUS.md`.
- The full suite must be green before claiming a batch is done.
- CI must keep the Linux, macOS and Windows matrix green; security, CodeQL and
  dependency-review workflows are blocking, not decorative.
- Never run tests that call paid APIs or the network.

### Offline boundaries to state honestly

- Language servers, browser drivers and release runners are external binaries.
- Real providers require credentials; use the local mock/fixture paths.
- GitHub filing requires a token; if absent, stop and say so.
- The desktop build is a local compile check; it is not a signed release.

---

## 9. Browser and UAT Rules

- Prefer the built-in `browser` tool and its fixture driver.
- If Chrome CDP is available, use one tab per active issue and recycle finished
  tabs. Never close the browser itself.
- Put screenshots in `/tmp/opencode/uat<issue>_<case>.png`.
- Browser automation must be fragmented: one short action or one state read per
  script, print the result, stop. Never batch navigation, clicks and assertions
  into one long script.
- Never use a raw WebSocket client to stand in for a browser when the task is
  visual.
- For a UI change, capture before/after evidence and check the real route.
- If browser tooling is unavailable, say exactly what was not exercised.

---

## 10. Documentation and Release

### Documentation

- `README.md`: what the product does today, commands, configuration, examples.
- `CHANGELOG.md`: dated, user-visible changes; keep `0.3.0` current until a
  release is cut.
- `STATUS.md`: per-issue implementation evidence and honest offline boundaries.
- `issues/`: full offline issue specifications and `manifest.json`.
- `openapi.json` and `sdk/`: regenerate with `scripts/gen_sdk.py`; never hand
  edit generated clients.
- Do not write plans into docs. Plans live in issues.
- Keep examples free of secrets and competitor names.

### Release and packaging

- Versioning follows `Cargo.toml`; update `Cargo.lock` with it.
- Packaging scripts: `scripts/install.sh`, `scripts/install.ps1`, and the
  tag-driven workflow in `.github/workflows/release.yml`.
- Do not build release binaries manually for local work. Debug builds are the
  default. Release builds belong to the packaging pipeline.
- Do not copy binaries into system paths during development.
- A release requires green tests, current SDK, current changelog, and explicit
  user approval.

---

## 11. Absolute Prohibitions

- ❌ Never change branches, commit, amend, rebase, tag, or push without approval.
- ❌ Never file or close a GitHub issue without credentials and evidence.
- ❌ Never mention competitor product names anywhere.
- ❌ Never commit secrets, `.env`, `providers.json`, `.vibe/`, or `target/`.
- ❌ Never create temp files, screenshots, logs or backups in the repo root.
- ❌ Never use `unwrap`, `expect`, `panic!`, `todo!` or `unimplemented!` outside
  tests.
- ❌ Never use `#[allow(...)]` or lint exceptions to silence a real problem.
- ❌ Never comment out code; fix it or delete it.
- ❌ Never add a dependency to avoid writing a small offline helper.
- ❌ Never fabricate test output, browser evidence, issue publication, or a
  provider response.
- ❌ Never weaken permissions, path confinement, or secret redaction for
  convenience.
- ❌ Never run `cargo` in parallel against the same `target/`.
- ❌ Never search or commit `target/`.
- ❌ Never rename the product or the `vibe` binary without approval.

---

## 12. State, Data and Configuration Discipline

- Configuration has one resolution path: defaults → user → team profile → project,
  with environment overrides applied consistently.
- Read paths through `config::config_dir()` and its helpers; never hardcode
  `.vibe` in a new module.
- Persisted session, snapshot, usage and audit files are append-only or
  atomically replaced. Never leave a half-written file on error.
- Session schemas carry a version. A breaking change needs a migration or a
  documented compatibility path; do not silently reinterpret old files.
- Usage and audit records are evidence. Never rewrite history to hide a failure.
- Team profiles are configuration, not code. Do not execute values from a
  profile; validate and parse them.
- Provider URLs, model names, and keys are data. Never compile them into source.
- If a new persisted format is introduced, document its path, version, and
  recovery behaviour in `STATUS.md` or the module docs.
- Do not store attachments, secrets, or full provider payloads in a session file.
- Keep one source of truth for a schema or enum; re-export it instead of copying
  the definition into another module.

---

## 13. Feature Delivery Workflow

Use this order for a new capability. It keeps the code, the tool surface, the
docs and the tests in sync.

### Step 1 — Plan in the issue

- State the problem, the owning module, the data/state changes, the CLI/API/tool
  surface, and the security implications.
- List the acceptance criteria before writing code.
- Check whether an existing issue (1–7 or the 28-issue backlog) already covers it.
- Do not create a new planning document when the issue can hold the plan.

### Step 2 — Implement in the owning module

1. Add or extend the state/types in the module that owns the domain.
2. Keep pure logic separate from I/O so it can be unit tested.
3. Add the smallest public surface needed: a CLI flag/command, a tool, or an
   HTTP route. Do not add all three unless the product genuinely needs them.
4. Route every side effect through the existing permission, snapshot, timeout,
   and error-handling helpers.
5. Add structured errors; never return a raw internal error to a user or API
   client.

### Step 3 — Expose it to the agent

- Add the tool definition in `ToolContext::available_definitions` or the static
  definition table.
- Add the dispatch arm in `tools::execute`.
- Add the permission category and a focused test.
- Update the tool list in `README.md` and any command catalog.
- Never make a capability reachable only through prompt text. The model must see
  a real tool or command definition.
- Keep tool output compact and machine-readable. The model turns JSON/text into
  user-facing prose; tools should not generate final marketing copy.

### Step 4 — Test

- Unit test the pure logic, including error paths.
- Add an integration test with a local fixture for I/O.
- Test the denied path as well as the allowed path.
- For a new HTTP route, test auth, validation, and the happy path.
- For a new tool, test malformed arguments and a missing configuration.

### Step 5 — Document

- `README.md` for user-visible behaviour and commands.
- `CHANGELOG.md` for the change.
- `STATUS.md` for per-issue evidence.
- `openapi.json` + `sdk/` when the HTTP surface changed.
- Inline comments only where the invariant is non-obvious.

### Step 6 — Verify and stop

- Run the full local gate.
- Record the evidence.
- Do not commit or push without approval.
- If a release is approved, follow the release-integrity rules below.

---

## 14. Tool and API Exposure Rules

- One capability, one canonical surface. Aliases are allowed only when an
  existing issue or compatibility contract requires them.
- Every tool must have: a name, a description, a JSON parameter schema, a
  permission category, an audit entry, and a test.
- Every HTTP route must appear in `openapi.json` and the generated SDK check.
- Keep request/response shapes stable; additive fields are preferred to renames.
- Auth is server-side. Never rely on prompt text or a UI hint for authorization.
- Mark destructive or privileged actions explicitly and gate them.
- Prefer JSON envelopes with `error.code` and `error.message` over free-form
  strings.
- Do not expose secrets, absolute host paths, or raw provider payloads in an API
  response.
- Do not add a new endpoint that duplicates an existing tool or CLI command
  without a compatibility reason.

---

## 15. Debugging and Error Response Rules

### Stop on errors

When an error appears during a build, test, or run:

1. Stop the current task.
2. Identify the exact error and context.
3. Fix the root cause, not the symptom.
4. Re-run the failing check.
5. Only then continue with other work.

Never ignore an error, never restart a process to “make it go away”, and never
loosen a test or a permission rule to hide the problem.

### Reproduce first

- For a bug, add a failing test or a minimal fixture before the fix when
  practical.
- Trace the data path backwards: UI/CLI → tool → module → file/provider → error.
- Search for the same pattern elsewhere before declaring the fix complete.
- Fix the smallest correct surface; do not rewrite a whole module for a one-line
  bug.
- Document non-obvious invariants with a short comment or a test name.

### Logs

- Write scratch logs to `/tmp/opencode/`, never the repo root.
- Never log tokens, keys, passwords, `.env` values, or full secret-bearing
  commands.
- Redact audit summaries before writing them.
- Keep server errors sanitized; log detail locally, return a safe message.

---

## 16. UI, Assets, Themes and Localization

### Local assets only

- ❌ No CDN links for scripts, fonts, icons, images or styles.
- The PWA is served by the binary and must work offline.
- TUI colors come from `src/theme.rs`; do not hardcode ad-hoc colors in widgets.
- The default theme is the reference; alternate themes may vary the accent color
  but must not invent a different layout or component language.
- Keep keybindings configurable through `src/keybind.rs`; do not hardcode a
  conflicting second binding set.
- Preserve the multipane TUI contract: chat, context/workspace, status/metrics,
  and a persistent input box.

### Localization

- The CLI is English today. If localization is introduced, every user-facing
  string must move to a catalog and all catalogs must be updated together.
- Never half-translate a surface or leave a hardcoded fallback that bypasses the
  catalog.
- Status messages in a web surface should use an appropriate live region so
  assistive technology receives updates.
- Do not add user-facing strings in tests or fixtures that could leak into the
  product.

### Accessibility and layout

- Do not remove focus handling, scrolling, or resize behaviour when refactoring
  panes.
- Keep the modal approval flow keyboard-complete (`y`, `a`, `n`, `Esc`).
- Do not introduce a web framework or a build step for the bundled PWA.

---

## 17. Performance, Linting and Technical Debt

- Run `cargo fmt --check` and `cargo check --all-targets` before claiming done.
- Run `cargo clippy` when available; aim for **0 warnings**. Do not add
  `#[allow(...)]` to silence a real issue.
- Avoid unnecessary `clone()`/`to_string()` in hot paths; measure before
  micro-optimizing.
- Bound every file read, directory walk, command, and network call.
- Keep long-running work off the UI thread.
- Track technical debt in three buckets: error handling (unwraps outside tests),
  performance (needless allocation), and file size (>450 lines).
- New modules stay under ~450 lines and should split before ~350. Existing large
  modules should be split when touched substantially instead of growing forever.
- Dependency hygiene: avoid duplicates, remove unused crates, and use exact
  versions for security-sensitive dependencies. Do not add a dependency for a
  small offline helper.
- Do not build release binaries for local development. Release builds belong to
  the packaging pipeline.
- If a test needs a container or VM, use the supported Incus workflow, keep it
  isolated, and clean it up. Check disk space before spawning more.
- ❌ Never search or commit `target/`.

---

## 18. Release Integrity and Production Safety

### Release from committed code

When (and only when) the user approves a release:

- Commit by area with explicit paths (`git add -- <paths>`), never `git add -A`.
- Write an English commit message that describes the change. No co-author lines
  or generated trailers.
- Push to the approved remote; never guess a remote or branch.
- Installed binaries must match a pushed commit.
- Keep rollback copies outside the repo and name them clearly.
- Re-run the full gate after the release build, not before only.
- Update the version, changelog, and SDK together.
- A fix found while validating a release is committed before the fixed binary is
  installed.

### Production safety

- ❌ Never touch a production service, database, container, firewall, or DNS
  record without explicit approval.
- ❌ Never modify iptables/NAT rules casually; confirm exact sources, ports, and
  destinations first.
- Back up a file to `/tmp/` before editing it outside the repo.
- Prefer CI/CD for deployment. Do not manually copy binaries or SSH into
  production as a shortcut.
- After any approved deployment, verify the health endpoint and the specific
  user-visible flow that changed.
- Never restart a service to “fix” an error; fix the actual problem first.

### Tags and packaging

- A version tag triggers the release workflow; do not create tags without
  approval.
- The release job owns release builds and installers.
- Verify the produced artifact and its checksums before announcing it.
- Do not commit generated release artifacts.

---

## 19. Desktop and Offline Packaging

- Desktop variants use **feature flags or runtime configuration**, not forks.
  The default build must remain unchanged.
- Offline-first: no downloads at first boot; required assets ship with the
  package or are resolved from an approved cache.
- Register the license of every third-party binary or asset before packaging it.
- Packaging scripts (`scripts/install.sh`, `scripts/install.ps1`) must remain
  syntax-checkable offline.
- The desktop crate is a compile check in this environment; it is not a signed
  installer.
- Test first-run or install flows in an isolated `HOME`/temporary directory;
  never press install or modify the real user profile during development.
- Never write credentials to first-run files or logs.
- Keep the launcher, PWA manifest, and install instructions consistent with the
  actual binary names.

---

## 20. Continuation Prompt

```
Continue in /home/rodriguez/src/botcoder. Follow AGENTS.md strictly:
1. Read the next open/offline issue and restate its acceptance criteria.
2. Implement offline; add focused tests and fixtures.
3. Run focused tests, then fmt, check, and the full test suite.
4. Fix every warning and error; no #[allow], no unwrap outside tests.
5. Keep files focused; split modules before they grow further.
6. Update README, CHANGELOG, and STATUS when behaviour changed.
7. Do not commit, push, change branches, or file issues without approval.
8. Record exact evidence; stop and state any real blocker.
```

**Memory:** offline first · batch by file · write once · verify last · never block
on a remote service · parallel only when files are disjoint · delete dead code ·
never fabricate evidence.

---

## 21. Definition of Done


An issue is done only when all of the following are true:

- [ ] The acceptance criteria are implemented in real code.
- [ ] Focused tests cover the new behaviour and pass.
- [ ] The full local gate passes.
- [ ] Offline boundaries are documented honestly.
- [ ] `STATUS.md` contains per-criterion evidence.
- [ ] `README.md` / `CHANGELOG.md` are updated when user-facing behaviour changed.
- [ ] No secrets, temp files, generated noise, or unrelated edits were added.
- [ ] No branch change, commit, push, or issue publication happened without
      approval.

If any item is blocked by something only the user can provide — a credential, a
decision, or a manual step — stop and state the blocker plainly instead of
pretending the item is complete.
