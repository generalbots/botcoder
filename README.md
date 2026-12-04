# General Bots Vibe CLI

Terminal AI coding agent with multi-provider streaming, sessions, permissions,
subagents and an HTTP surface. Single Rust binary; everything runs locally.

## Install / run

```bash
git clone https://github.com/generalbots/botcoder
cd botcoder
cargo run --bin vibe
```

Or from a release: `bash scripts/install.sh`.

```bash
vibe --help
vibe --version
vibe --plan
vibe --resume
vibe --list-sessions
```

## Configuration

Priority: `.vibe/providers.json` → `providers.json` → `VIBE_LLM_*` → legacy
`LLM_*` variables.

```json
{
  "active_provider": "deepseek",
  "project_root": ".",
  "max_iterations": 12,
  "providers": [
    {
      "name": "deepseek",
      "api_type": "openai",
      "base_url": "https://api.deepseek.com/v1",
      "api_key": "${DEEPSEEK_API_KEY}",
      "default_model": "deepseek-chat"
    }
  ]
}
```

`api_type` is `openai` (Chat Completions) or `anthropic` (Messages API).
Settings, permissions, formatters, themes and keybinds live in
`.vibe/config.json`. See `providers.example.json` and `.env.example`.

Use `/connect` to list the built-in provider presets. `/connect <id>` asks for a
key (or connects immediately when the provider is keyless); `/connect <id> <key>`
connects directly. Kilo Free and local Ollama/LM Studio are keyless. The key is
written to `.vibe/providers.json`, which is git-ignored and never printed.

## Features

- **Providers** — built-in presets (`/connect`), OpenAI-compatible and Anthropic,
  real SSE streaming; keyless free/local options; live model catalog.
- **Tools** — read/write/edit/list/find/grep, execute, `run_code` (Python, Node,
  shell), save_plan, web search/fetch, tests, git, LSP diagnostics after edits,
  skills, browser,
  `open`, `now`, `thinking`, and MCP/plugin tools. Independent read-only calls
  run in parallel with `/parallel on|off|max <1-8>`; mutations stay ordered.
  `execute_command` can start a detached background command and return its pid
  and log path.
- **Safety** — project-root confinement, permission engine, plan mode,
  read-only mode, command timeouts, per-turn snapshots and undo.
- **Sessions** — persisted, resumable, listed.
- **Context** — token estimate and automatic compaction with safe tool-pair cuts.
- **Extensibility** — MCP servers, external plugins, skills, commands, subagents.
- **Surfaces** — TUI, `vibe serve` HTTP API with SSE + installable PWA,
  desktop launcher.
- **Automation** — mission mode with a judge loop, interval/cron jobs, daemon.
- **Operations** — model catalog/costs, usage ledger, cost-aware routing,
  layered team configuration, hot reload.

## TUI

| Key | Action |
|---|---|
| `i` / `Enter` | type |
| `Enter` | send |
| `Esc` | cancel / quit |
| `q` | quit |
| `↑` / `↓`, `PgUp` / `PgDn` | scroll conversation |
| `Home` / `End` | top / bottom |
| `w` / `s` | scroll tool pane |
| `Ctrl+P` | toggle plan/build |

Commands: `/help`, `/connect [list|<id> [key]]`, `/connect disconnect <id>`,
`/provider`, `/model`, `/models`, `/add`, `/attach`,
`/detach`, `/attachments`, `/sessions`, `/resume`, `/new`, `/rename`,
`/delete <id> confirm`, `/session`, `/undo`, `/redo`, `/diff`, `/snapshots`,
`/plan`, `/build [confirm]`, `/parallel [on|off|max <1-8>]`, `/tools`,
`/skills`, `/skill`, `/commands`, `/agents`, `/agent`, `/theme`, `/context`,
`/usage`, `/usage reset`, `/reload`, `/mcp`, `/mcp tools`,
`/plugins [tools|logs|reload]`, `/browser`, `/format`, `/test`, `/diagnostics`,
`/status`, `/commit`, `/branch`, `/pr`, `/clear`, `/quit`.

When a tool needs approval, the TUI shows a modal with the category and subject:

```
Allow shell ?
cargo test
[y] once  [a] always this session  [n] deny  [esc] deny
```

`a` is remembered in memory for the session only; every decision is appended to
`.vibe/audit.jsonl` with secret-looking values redacted. Pass `--yes` to approve
asks automatically, `--read-only` to deny every mutation, or `--json-events` to
deny asks and emit JSON permission events without prompting.

Configuration inspection:

```bash
vibe config layers
vibe config explain permissions
vibe config validate
```

## HTTP server

```bash
vibe serve --port 8787
```

The bearer token is printed once (or pass `--token`). Endpoints: `/health`,
`/api/sessions`, `/api/sessions/{id}`, `/api/sessions/{id}/messages`,
`/api/sessions/{id}/stream` (SSE), `/api/models`, `/api/tools`,
`/openapi.json`, plus the bundled web UI at `/`.

## Mission mode and automation

```bash
vibe run --goal "make cargo test pass" --max-turns 20
vibe automate list
vibe automate add --name nightly --every 24h --prompt "Run tests and fix one failure"
vibe automate run --name nightly
vibe daemon
```

## Extensions

```
.vibe/mcp.json        MCP servers (stdio or http)
.vibe/plugins.json    external JSON-RPC plugins
.vibe/browser.json    browser driver
.vibe/agents/*.md     subagent definitions
.vibe/skills/**/SKILL.md
.vibe/commands/*.md
```

Repository map and per-issue status: `STATUS.md`. Backlog: `issues/`.
Contribution and operating rules: `AGENTS.md`. Security policy: `SECURITY.md`.

## Development

```bash
cargo test
cargo test --test live_providers -- --ignored --nocapture   # optional, network
python3 scripts/gen_sdk.py --check
PYTHONPATH=sdk/python python3 -m unittest discover -s sdk/python/tests
node --experimental-strip-types sdk/typescript/test/client.test.mjs
cargo build --manifest-path desktop/Cargo.toml
```

CI runs the full quality suite on Linux, macOS and Windows
(`.github/workflows/ci.yml`). Security scans (full-history secret scan, SBOM,
dependency review, CodeQL) run in `.github/workflows/security.yml` and
`.github/workflows/codeql.yml`. Releases are tag-driven and publish
`SHA256SUMS` (`.github/workflows/release.yml`).

## License

MIT
