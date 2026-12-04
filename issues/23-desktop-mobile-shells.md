# Ship desktop and mobile shells on top of the API

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 13 (HTTP API + web UI)

## Problem

The product is terminal-only. Users who want a windowed app or a phone view must
use a separate tool, and there is no shared surface to review sessions away from
the desk.

## Goal

Provide thin shells that reuse the HTTP API and session store:

1. **Desktop shell** — a native window hosting the bundled web UI, with a project
   picker and a menu bar.
2. **Mobile web app** — the same UI as an installable progressive web app for
   read-and-reply on the go.

The agent, tools and permissions live in the CLI server; shells never reimplement
them.

## Desktop shell requirements

- Opens a window pointing at a locally spawned `vibe serve` instance on an
  ephemeral port.
- Project picker writes the chosen path to the server session request.
- Menu: new session, open project, toggle plan mode, quit.
- Closing the window stops the child server if the shell started it.
- Must run offline against `127.0.0.1` only.
- Build artifacts for Linux, macOS and Windows; document the toolchain.
- No auto-update in the first version.

## Mobile web app requirements

- Served by `vibe serve --allow-remote` behind the user's own TLS proxy.
- Installable manifest (`name`, icons, `display: standalone`).
- Screens: session list, conversation, composer, tool log.
- Read and reply only; no file editing from mobile.
- Offline banner when the server is unreachable.
- Token stored in `sessionStorage`, never in the URL.

## Shared client

- A small TypeScript client in `web/client.ts` generated from the OpenAPI
  document, used by both shells.
- No framework requirement; plain DOM is acceptable.
- All assets bundled; no CDN.

## Files to create

```
desktop/            # shell project, points at the API
web/manifest.json
web/client.ts
web/app.js
web/styles.css
```

## Acceptance criteria

- [ ] Desktop shell opens and lists existing sessions from the CLI.
- [ ] Creating a session in the shell persists to `.vibe/sessions`.
- [ ] Closing the shell stops a server it started.
- [ ] The mobile PWA is installable and shows the session list.
- [ ] Mobile cannot edit files (the composer hides edit affordances and the server
      rejects write requests from read-only tokens).
- [ ] Both shells work with no external network access.

## Tests

- Manual smoke checklist committed as `desktop/SMOKE.md` and `web/SMOKE.md`.
- `web/client` unit tests for request shaping (mock fetch).
- Server test asserting a read-only token cannot call mutating endpoints.

## Out of scope

- App-store distribution.
- Push notifications.
- Native mobile code.
