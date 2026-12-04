# Add a browser verification tool with a pluggable driver

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 05 (permissions), 02 (MCP optional)

## Problem

The agent can change a web application but cannot check that it still renders or
that a flow works. Verification stops at unit tests.

## Goal

Provide browser actions through a small, documented driver protocol. The CLI does
not bundle a browser; the user configures a driver command that controls one.

## Configuration

`.vibe/browser.json`:

```json
{
  "driver": {
    "command": "python3",
    "args": ["-u", "/abs/path/browser_driver.py"],
    "timeout_ms": 20000
  },
  "screenshot_dir": ".vibe/screenshots",
  "allowed_hosts": ["localhost", "127.0.0.1"]
}
```

- If no driver is configured, the `browser` tool is not registered.
- `allowed_hosts` gates navigation; a URL whose host is not listed is refused.
- Screenshots are written under `screenshot_dir` with a timestamped name.

## Driver protocol

One JSON object per line over stdin, one JSON reply per line over stdout.

Request:

```json
{"id":1,"action":"open","url":"http://localhost:3000"}
{"id":2,"action":"click","selector":"#login"}
{"id":3,"action":"type","selector":"#user","text":"admin"}
{"id":4,"action":"text","selector":"main"}
{"id":5,"action":"screenshot","path":".vibe/screenshots/x.png"}
{"id":6,"action":"close"}
```

Reply:

```json
{"id":1,"ok":true,"result":{"title":"Home"}}
{"id":2,"ok":false,"error":"selector not found: #login"}
```

- Unknown actions return `ok: false`.
- The CLI enforces the timeout and kills the driver on expiry.
- Driver stderr goes to a 200-line ring buffer shown by `/browser logs`.

## Model-facing tool

```
browser(action, url?, selector?, text?, path?) -> string
```

Allowed actions: `open`, `click`, `type`, `text`, `screenshot`, `close`.

- `open` validates the host against `allowed_hosts`.
- `screenshot` refuses paths outside `screenshot_dir`.
- `text` output is capped at 8,000 characters.
- Every call is permission category `browser`.

## Commands

- `/browser open <url>`
- `/browser screenshot [path]`
- `/browser logs`
- `/browser close`

## Files to create

```
src/browser/mod.rs      # driver lifecycle, tool adapter
src/browser/protocol.rs # request/reply types + line framing
src/browser/config.rs   # .vibe/browser.json
```

## Acceptance criteria

- [ ] With no driver configured, the tool is absent.
- [ ] A fixture driver handles open/click/type/text/screenshot.
- [ ] Navigation to a host not in `allowed_hosts` is refused before contacting the driver.
- [ ] A screenshot path outside the configured directory is refused.
- [ ] A driver that hangs is killed at the timeout and returns a failure.
- [ ] `/browser logs` shows the stderr tail.
- [ ] Screenshots are never written outside the project root.

## Tests

- `browser::tests::parses_reply`
- `browser::tests::rejects_disallowed_host`
- `browser::tests::confines_screenshot_path`
- `browser::tests::timeout_kills_driver`
- `tests/browser_driver.rs`: python3 fixture echo driver; assert each action.

## Out of scope

- Bundling a browser engine.
- Recording video.
- Accessibility audits.
