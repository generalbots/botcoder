# Add a Model Context Protocol client

**Product:** General Bots Vibe CLI
**Priority:** P0
**Type:** feature
**Depends on:** none

## Problem

The CLI can only use its five built-in tools. There is no way to attach external
tool servers, so capabilities such as browser control, database access or
issue-tracker actions cannot be added without editing Rust code.

## Goal

Support the Model Context Protocol (MCP) over stdio and over HTTP, discover the
tools each server exposes, expose them to the model, and execute them safely.

## Configuration

New file `.vibe/mcp.json` (legacy `mcp.json` also accepted):

```json
{
  "servers": {
    "docs": {
      "transport": "stdio",
      "command": "python3",
      "args": ["-u", "/abs/path/server.py"],
      "env": { "TOKEN": "${DOCS_TOKEN}" },
      "cwd": "."
    },
    "remote": {
      "transport": "http",
      "url": "https://example.test/mcp",
      "headers": { "Authorization": "Bearer ${REMOTE_TOKEN}" }
    }
  }
}
```

- `${VAR}` placeholders are expanded with the existing `config::expand_env`.
- A missing or malformed file must not stop the CLI; log one warning line.
- Invalid server entries are skipped individually, not fatally.

## Protocol requirements

- JSON-RPC 2.0.
- stdio framing: one JSON object per line, UTF-8, no embedded newlines.
- Handshake sequence:
  1. send `initialize` with `protocolVersion: "2024-11-05"`,
     `clientInfo: { name: "vibe", version: <CARGO_PKG_VERSION> }`,
     `capabilities: {}`.
  2. read the result; accept any protocol version the server returns.
  3. send `notifications/initialized`.
  4. call `tools/list` and store the result.
- `tools/call` sends `{ name, arguments }` and returns the server's content
  array. Concatenate `text` items; mark non-text items as `[<type>]`.
- Request ids are monotonically increasing integers per server.
- Every request has a 30s timeout. On timeout, return an error result; never hang
  the UI thread.
- stderr from a stdio server is captured into a ring buffer of 200 lines and shown
  by `/mcp logs <name>`.

## Tool naming

Expose each remote tool as `<server>__<tool>` (double underscore). The displayed
description must include the server name. Arguments are passed through as JSON.

## Lifecycle

- Start configured servers lazily on first use, not at launch.
- On CLI exit, send `shutdown` when supported, then kill the child after 2s.
- If a stdio server exits unexpectedly, restart it at most once per session.

## TUI / commands

- `/mcp` lists servers with status: `idle | starting | ready | error`.
- `/mcp tools [server]` lists discovered tools.
- `/mcp logs <server>` shows the captured stderr tail.
- `/mcp reconnect <server>` restarts one server.
- Tool pane shows `→ server__tool({...})` and `✓/✗`.

## Files to create

```
src/mcp/mod.rs        # registry, lifecycle, merged tool list
src/mcp/protocol.rs   # JSON-RPC types + line framing
src/mcp/stdio.rs      # child process transport
src/mcp/http.rs       # POST transport (json or text/event-stream reply)
src/mcp/config.rs     # .vibe/mcp.json parsing + validation
```

## Integration points

- `src/tools.rs`: add `pub fn external_definitions(&self) -> Vec<ToolDef>` and
  `pub async fn execute_external(&self, name, args) -> ToolResult` to a new
  `ToolRuntime` that owns the MCP registry. Do not make `tools::execute` async
  recursive; keep built-ins separate.
- `src/app.rs`: build one `ToolRuntime` at startup and pass it to the agent loop.
- Permission engine (separate issue) must gate every external call as `network`.

## Error handling

- No `unwrap`, `expect`, `panic!`, `todo!` in production paths.
- All failures become `ToolResult { ok: false, output: "<reason>" }`.
- Never print tokens or headers in logs; redact values longer than 8 chars.

## Acceptance criteria

- [ ] A stdio server exposing one echo tool is discovered and callable.
- [ ] A server that returns a JSON-RPC error produces a failed tool result, not a panic.
- [ ] A server that never answers times out after 30s and the CLI stays responsive.
- [ ] Removing a server from config and restarting removes its tools from the prompt.
- [ ] `/mcp`, `/mcp tools`, `/mcp logs`, `/mcp reconnect` all work.
- [ ] No secret appears in the tool pane or logs.

## Tests

- `protocol::tests::frames_multiple_messages`
- `protocol::tests::rejects_malformed_line`
- `config::tests::expands_environment_placeholders`
- `tests/mcp_stdio.rs`: spawn `tests/fixtures/mcp_echo_server.py` (python3),
  assert initialize + tools/list + tools/call round trip. Skip the test with a
  printed note when `python3` is unavailable.
- `tests/mcp_timeout.rs`: a fixture that sleeps forever; assert a timeout result
  within 35s.

## Out of scope

- MCP resources and prompts (tools only).
- OAuth for remote servers.
