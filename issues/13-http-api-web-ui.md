# Expose an HTTP API and a local web UI

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 03 (sessions), 05 (permissions)

## Problem

The CLI can only be driven from a terminal. There is no programmatic interface
and no browser surface for reviewing sessions or streaming a reply.

## Goal

Add `vibe serve`, which starts an authenticated HTTP server that exposes the same
agent loop, plus a small bundled web UI.

## Command

```
vibe serve [--host 127.0.0.1] [--port 8787] [--token <TOKEN>] [--allow-remote]
```

- Default host `127.0.0.1`; refuse a non-loopback host unless `--allow-remote`.
- Token resolution: `--token`, then `VIBE_SERVER_TOKEN`, then an
  auto-generated token printed once to the terminal.
- Every route except `GET /health` requires `Authorization: Bearer <token>`.
- Constant-time token comparison; never log the token.

## Endpoints

| Method | Path | Purpose |
|---|---|---|
| GET | `/health` | `{"status":"ok","version":...}` |
| GET | `/api/sessions` | list session metadata |
| POST | `/api/sessions` | create `{provider?, model?, project_root?}` |
| GET | `/api/sessions/{id}` | full session |
| DELETE | `/api/sessions/{id}` | delete session |
| POST | `/api/sessions/{id}/messages` | append user message |
| GET | `/api/sessions/{id}/stream` | SSE of assistant deltas/tools |
| GET | `/api/models` | catalog + provider availability |
| GET | `/api/tools` | tool names and descriptions |
| GET | `/openapi.json` | OpenAPI 3.1 document |
| GET | `/` | bundled web UI |

Errors use `{"error":{"code":"...","message":"..."}}` with correct status codes:
400 validation, 401 auth, 404 missing, 409 busy, 500 internal. Never leak
provider keys or file contents in errors.

## SSE format

Each event is `event: <type>` + `data: <json>`:

- `delta` `{"text":"..."}`
- `tool_start` `{"name":"...","arguments":"..."}`
- `tool_end` `{"name":"...","ok":true,"output":"..."}`
- `done` `{}
- `error` `{"message":"..."}`

One in-flight turn per session; a second request returns 409.

## Web UI

- One `index.html` embedded with `include_str!`, plus inline CSS/JS (no CDN).
- Session list, message view, streaming output, tool log, model selector.
- Token entered once and kept in `sessionStorage`.
- No build step.

## Files to create

```
src/server/mod.rs      # router, state, auth middleware
src/server/routes.rs   # handlers
src/server/sse.rs      # event encoding
src/server/openapi.rs  # static OpenAPI JSON
src/server/web/index.html
```

Add `axum = "0.7"` and `tower-http = { version = "0.5", features = ["trace"] }`.

## Acceptance criteria

- [ ] `vibe serve` prints the bound address and a token when auto-generated.
- [ ] Requests without a token get 401 on every non-health route.
- [ ] `POST /api/sessions` creates a session loadable from the CLI.
- [ ] Streaming a message emits `delta`, `tool_*` and `done` in order.
- [ ] A second concurrent turn on the same session returns 409.
- [ ] `/openapi.json` is valid JSON with every route listed.
- [ ] The web UI works with only local assets.
- [ ] Bind to a public interface is refused without `--allow-remote`.

## Tests

- `server::tests::rejects_missing_token`
- `server::tests::accepts_bearer_token`
- `server::tests::sse_encodes_events`
- `server::tests::session_crud_roundtrip`
- `tests/server_smoke.rs`: spawn on port 0, hit `/health`, create a session,
  stream one message against a mock provider, assert event order.

## Out of scope

- TLS termination (put a reverse proxy in front).
- Multi-user accounts.
- WebSocket transport.
