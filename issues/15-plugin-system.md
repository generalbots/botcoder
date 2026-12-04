# Add an external-process plugin system

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 02 (JSON-RPC plumbing), 05 (permissions)

## Problem

Adding capabilities requires editing and recompiling Rust. There is no extension
point for teams to add tools or hooks without touching the core crate.

## Goal

Load external programs that speak a documented JSON-RPC protocol over stdio, and
let them contribute tools and lifecycle hooks. A crashing plugin must never crash
the CLI.

## Configuration

`.vibe/plugins.json`:

```json
{
  "plugins": {
    "notes": {
      "command": "python3",
      "args": ["-u", "/abs/path/notes_plugin.py"],
      "env": { "NOTES_DIR": "${NOTES_DIR}" },
      "timeout_ms": 10000
    }
  }
}
```

- `${VAR}` expansion uses `config::expand_env`.
- `timeout_ms` defaults to 10,000 and is clamped to 60,000.
- A plugin that fails to start is disabled with one warning; others still load.

## Protocol (JSON-RPC 2.0, one object per line)

After start, the CLI calls `plugin.manifest`:

```json
{"jsonrpc":"2.0","id":1,"method":"plugin.manifest","params":{}}
```

The plugin replies with:

```json
{"jsonrpc":"2.0","id":1,"result":{
  "name":"notes",
  "version":"1.0.0",
  "tools":[
    {"name":"search","description":"Search notes.",
     "parameters":{"type":"object","properties":{"q":{"type":"string"}},"required":["q"]}}
  ],
  "hooks":["on_tool_before","on_tool_after"]
}}
```

- Tool names are exposed as `plugin__<plugin>__<tool>`.
- `tools/call` params: `{"tool":"search","arguments":{...}}`.
- Hooks are notifications:
  `{"method":"hook.on_tool_before","params":{"tool":"read_file","arguments":{}}}`
  and `hook.on_tool_after` with `{"ok":true,"output_chars":42}`.
- Unknown methods must be answered with JSON-RPC error `-32601`.

## Execution rules

- Tool calls are permission category `network`.
- Each call has the configured timeout; on expiry the child is killed and marked
  `error`, and the tool returns a failure.
- Restart a crashed plugin at most once; then disable it for the session.
- Plugin stderr is captured into a 200-line ring buffer shown by
  `/plugins logs <name>`.
- Never pass environment variables that look like secrets unless they are listed
  explicitly in the plugin config.

## Commands

- `/plugins` — list with status `ready | disabled | error`.
- `/plugins tools <name>` — list contributed tools.
- `/plugins logs <name>` — stderr tail.
- `/plugins reload <name>` — restart and re-read the manifest.

## Files to create

```
src/plugins/mod.rs      # registry, lifecycle
src/plugins/protocol.rs # JSON-RPC line framing
src/plugins/config.rs   # .vibe/plugins.json
src/plugins/hooks.rs    # before/after notification dispatch
```

Integrate with `tools::ToolRuntime` the same way MCP tools are integrated; keep
the built-in tools untouched when no plugin is configured.

## Acceptance criteria

- [ ] A fixture plugin contributes one tool and the model can call it.
- [ ] A plugin that returns a JSON-RPC error yields a failed tool result.
- [ ] A plugin that sleeps past the timeout is killed and the CLI continues.
- [ ] A plugin crash is restarted once and then disabled.
- [ ] Hooks fire before and after every built-in tool call.
- [ ] `/plugins`, `/plugins tools`, `/plugins logs`, `/plugins reload` work.
- [ ] No secret env var is passed unless explicitly configured.

## Tests

- `plugins::tests::parses_manifest`
- `plugins::tests::rejects_duplicate_tool_names`
- `plugins::tests::timeout_disables_plugin`
- `plugins::tests::hook_payload_shape`
- `tests/plugin_stdio.rs`: python3 fixture implements manifest + one echo tool.

## Out of scope

- Loading native shared libraries.
- A plugin marketplace.
- Sandboxing plugin processes at the OS level.
