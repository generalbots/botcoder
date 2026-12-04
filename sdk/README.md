# Vibe SDKs

Typed clients for the HTTP API exposed by `vibe serve`.

- `typescript/src/client.ts` — `fetch` only, no runtime dependencies.
- `python/vibe/client.py` — standard library only.

Both expose sessions, messages, models, tools and the SSE stream. Errors carry
`status`, `code` and `message`.

## Generate / verify

```bash
python3 scripts/gen_sdk.py
python3 scripts/gen_sdk.py --check
```

`--check` fails when the committed SDK metadata is stale relative to
`openapi.json`.

## Usage

```ts
const client = new VibeClient({ baseUrl: "http://127.0.0.1:8787", token });
for await (const event of client.messages.stream(sessionId, "hello")) {
  if (event.type === "delta") process.stdout.write((event.data as any).text);
}
```

```python
from vibe import VibeClient

client = VibeClient("http://127.0.0.1:8787", token)
for event in client.stream(session_id, "hello"):
    print(event)
```
