# Integrate language servers for diagnostics

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 05 (permissions)

## Problem

After an edit the agent only sees compiler output when it explicitly runs a
build. There is no live diagnostics channel, so type errors and unresolved
imports are invisible until a full command run.

## Goal

Spawn configured language servers, publish file changes, collect diagnostics,
and feed them back to the agent and the UI.

## Configuration

`.vibe/lsp.json`:

```json
{
  "servers": {
    "rust": {
      "command": "rust-analyzer",
      "args": [],
      "extensions": [".rs"],
      "root_markers": ["Cargo.toml"]
    },
    "typescript": {
      "command": "typescript-language-server",
      "args": ["--stdio"],
      "extensions": [".ts", ".tsx"],
      "root_markers": ["package.json", "tsconfig.json"]
    }
  }
}
```

- Servers start lazily on first matching file.
- A missing binary is reported once and the feature degrades silently.
- `root_markers` select the workspace root: walk up from the file until a marker
  exists; fall back to the project root.

## Protocol

- LSP over stdio with `Content-Length` framing:
  `Content-Length: N\r\n\r\n<json>`.
- Handshake: `initialize` (rootUri as `file://`, capabilities with
  `textDocument.publishDiagnostics`), then `initialized`.
- On open/edit: `textDocument/didOpen` once, then `textDocument/didChange` with
  full text (`contentChanges: [{ text }]`), `textDocument/didSave`.
- Collect `textDocument/publishDiagnostics` notifications per URI.
- Wait for diagnostics after an edit with a 2s debounce and a 5s cap.
- Shut down with `shutdown` + `exit`; kill after 2s.

## Surface

- Tool `diagnostics(path?)`: returns diagnostics for one file or the whole
  workspace, capped at 50 entries:
  `path:line:col severity message`.
- After a successful `write_file`/`edit_file`, append a diagnostics section to the
  tool result when the language server reports problems. Cap at 20 lines.
- `/diagnostics [path]` prints the same in the conversation pane.
- Status pane shows `LSP: ready|idle|error` per active server.

## Files to create

```
src/lsp/mod.rs      # manager, lazy startup, file routing
src/lsp/config.rs   # .vibe/lsp.json
src/lsp/client.rs   # framing, request/response, notifications
src/lsp/model.rs    # Diagnostic, Severity, Position
```

## Error handling

- Every LSP failure becomes a warning or a failed tool result; no panic.
- A server that emits malformed JSON is restarted once, then disabled with a
  one-line notice.
- Diagnostics are capped and truncated with a marker to protect the context.

## Acceptance criteria

- [ ] Editing a `.rs` file with a type error shows a diagnostic within 5s.
- [ ] `diagnostics` tool returns `path:line:col` entries.
- [ ] A missing language-server binary does not break startup.
- [ ] No server is spawned for file types with no configuration.
- [ ] `/diagnostics` works with and without an active server.

## Tests

- `lsp::tests::parses_content_length_frames`
- `lsp::tests::routes_extension_to_server`
- `lsp::tests::finds_root_marker`
- `lsp::tests::caps_diagnostics`
- `tests/lsp_mock.rs`: a python3 fixture that speaks LSP and publishes one
  diagnostic; assert the manager surfaces it. Skip with a note if python3 is
  absent.

## Out of scope

- Hover, completion, code actions, rename.
- Installing language servers automatically.
