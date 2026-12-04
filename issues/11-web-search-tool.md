# Add web search and page fetch tools

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 05 (permissions), 02 (MCP optional)

## Problem

The agent can only use local files. When a task touches an unfamiliar library or
an upstream error message, it has no way to look anything up.

## Goal

Two permission-gated tools backed by a configurable search endpoint:

- `web_search(query, max_results?)` → ranked results with title, URL, snippet.
- `fetch_url(url)` → readable text extracted from a page, size-capped.

No vendor is hardcoded; the endpoint contract is documented and testable.

## Configuration

`.vibe/config.json`:

```json
{
  "websearch": {
    "endpoint": "https://search.example.test/v1/search",
    "api_key": "${SEARCH_API_KEY}",
    "method": "GET",
    "query_param": "q",
    "limit_param": "limit",
    "headers": {},
    "result_path": "results",
    "title_field": "title",
    "url_field": "url",
    "snippet_field": "snippet"
  }
}
```

- `method` is `GET` or `POST`.
- `result_path` is a dot path into the JSON response (empty means the root array).
- When `endpoint` is empty, the tool is not registered at all.
- `fetch_url` needs no configuration.

## Response contract

Internally:

```rust
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}
```

Cap at `max_results` (default 5, maximum 10). Format the tool output as:

```
1. <title>
   <url>
   <snippet>
```

Reject empty queries and queries longer than 500 characters.

## fetch_url

- Only `http` and `https`.
- Refuse localhost, `127.0.0.0/8`, `::1`, and plain private ranges
  (`10/8`, `172.16/12`, `192.168/16`, `169.254/16`) to avoid local probing.
- 15s timeout, 2 MiB response cap, follow at most 3 redirects.
- Strip `<script>`, `<style>`, `<nav>`, `<footer>` blocks, then collapse tags to
  text. Do not add an HTML parser dependency; a small tag-stripper is enough.
- Cap returned text at 20,000 characters with a truncation marker.
- Send a normal `User-Agent: vibe/0.2`.

## Caching

- In-memory cache keyed by `(query, max_results)` for 10 minutes, cap 200 entries.
- `fetch_url` cache keyed by URL for 5 minutes.

## Permissions and display

- Both tools are category `network`; they go through the permission engine.
- Tool pane shows the query or URL, never the API key.
- The model is instructed in `src/prompt.rs` to cite URLs it used.

## Files to create / change

- `src/websearch.rs`: config, client, result parsing, cache, HTML stripping.
- `src/tools.rs`: register the two tools; pass the runtime through `ToolContext`.
- `src/app.rs`: build the search client at startup.
- `src/config.rs`: parse the `websearch` section.

## Acceptance criteria

- [ ] With no endpoint configured, `web_search` is absent from the tool list.
- [ ] A mock endpoint returning the documented shape yields formatted results.
- [ ] `max_results` is clamped to 10.
- [ ] `fetch_url` refuses `http://127.0.0.1`.
- [ ] `fetch_url` strips script and style content.
- [ ] Oversized pages are truncated, not rejected.
- [ ] Secrets never appear in tool output or logs.

## Tests

- `websearch::tests::parses_result_path`
- `websearch::tests::clamps_limits`
- `websearch::tests::rejects_private_hosts`
- `websearch::tests::strips_script_and_style`
- `websearch::tests::cache_hit_avoids_second_request`
- `tests/websearch_mock.rs`: local HTTP server returns two results; assert text.

## Out of scope

- Ranking or re-ranking.
- Authenticated page fetches.
- JavaScript-rendered pages.
