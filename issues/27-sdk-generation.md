# Generate typed SDK clients from the API

**Product:** General Bots Vibe CLI
**Priority:** P3
**Type:** feature
**Depends on:** 13 (HTTP API)

## Problem

The HTTP API is documented but there is no typed client, so every integration
re-implements request shapes, auth and SSE parsing.

## Goal

Generate and test two thin clients from the OpenAPI document:

- TypeScript (`sdk/typescript/`), usable in Node and the browser.
- Python (`sdk/python/`), standard library only.

Both must cover sessions, messages, models, tools and the SSE stream.

## Generation

- Treat `vibe serve --print-openapi` as the source of truth.
- Commit the generated code and the generator script so builds do not require the
  CLI to run.
- `scripts/gen_sdk.py` reads the OpenAPI JSON and renders both clients from small
  templates. No external code generator dependency.
- CI regenerates and fails when the committed output differs.

## TypeScript client

```ts
const client = new VibeClient({ baseUrl, token });
const sessions = await client.sessions.list();
const session = await client.sessions.create({ provider: "default" });
for await (const event of client.messages.stream(session.id, "hello")) {
  if (event.type === "delta") process.stdout.write(event.text);
}
```

- Uses `fetch` only; no runtime dependency.
- SSE parsing handles multi-line `data:` and `event:` fields, blank-line
  boundaries, and reconnection is left to the caller.
- Throws `VibeApiError` with `status`, `code`, `message`.

## Python client

```python
from vibe import VibeClient
client = VibeClient(base_url, token)
for event in client.stream(session_id, "hello"):
    print(event)
```

- `urllib.request` only.
- SSE parser yields dicts.
- Raises `VibeApiError` on non-2xx.

## Error model

Both clients expose the server's `{"error":{"code","message"}}` unchanged and
never include the token in error messages.

## Files to create

```
scripts/gen_sdk.py
sdk/typescript/package.json
sdk/typescript/src/client.ts
sdk/python/vibe/__init__.py
sdk/python/vibe/client.py
sdk/README.md
```

## Acceptance criteria

- [ ] Regeneration is deterministic: running twice produces no diff.
- [ ] TS client lists and creates sessions against a local server.
- [ ] TS stream yields `delta`, `tool_start`, `tool_end`, `done`.
- [ ] Python client performs the same operations.
- [ ] A 401 raises a typed error with status 401.
- [ ] SSE parser handles an event split across two network chunks.
- [ ] CI fails when generated files are stale.

## Tests

- `sdk/typescript/test/client.test.ts` against a mock server.
- `sdk/python/tests/test_client.py` against a mock server.
- `scripts/tests/test_gen_sdk.py` snapshot test.
- SSE parser unit tests with split chunks in both languages.

## Out of scope

- Publishing packages to registries.
- Retries with exponential backoff.
- GraphQL.
