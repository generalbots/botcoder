# Compact long conversations automatically

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 03 (sessions), provider work

## Problem

Long sessions eventually exceed the model context and the request fails. There is
no summarisation, trimming or warning.

## Goal

Estimate context size, and when it crosses a threshold, replace older turns with
a compact summary while preserving the most recent turns and tool-call integrity.

## Sizing

- Estimate tokens as `ceil(chars / 4)` over role + content + tool arguments.
- Prefer provider-reported `usage.total_tokens` for the last request when
  available; the estimate is the fallback.
- Config (`.vibe/config.json`):

```json
{
  "compaction": {
    "enabled": true,
    "trigger_ratio": 0.75,
    "context_window": 128000,
    "keep_recent_messages": 8
  }
}
```

- Trigger when `estimated >= context_window * trigger_ratio`.
- `context_window` may be overridden per model by the provider catalog issue.

## Compaction algorithm

1. Choose a cut index at a **safe boundary**:
   - never split an assistant message that has `tool_calls` from its following
     `tool` messages;
   - the cut must land before a `user` or `assistant` text message.
2. Keep the system prompt and the last `keep_recent_messages` messages.
3. Summarise everything between them with one model call:
   - system: "Summarise the conversation for another agent. Preserve decisions,
     file paths, commands run, errors, and unresolved tasks. Use terse bullets."
   - user: the serialised removed messages.
   - max output: 600 tokens; temperature 0.
4. Replace the removed span with one `Message::system`:
   `Earlier conversation summary:\n<text>`.
5. Record `compactions` count in the session.

If the summariser call fails, fall back to truncation: drop the oldest messages
at a safe boundary and insert `Earlier messages were removed to fit the context.`
Never lose the system prompt or the recent window.

## Commands

- `/compact` runs compaction immediately.
- `/context` prints estimated tokens, context window, percentage, and whether
  compaction is armed.
- Automatic compaction runs before a request when the trigger is crossed; emit a
  system line `compacted N messages into a summary`.

## Files to create / change

- `src/context.rs`: `estimate`, `safe_cut`, `compact`, `fallback_truncate`.
- `src/config.rs`: compaction settings with defaults.
- `src/app.rs`: call before the agent turn; `/compact`, `/context`.
- `src/session.rs`: persist compaction count.

## Acceptance criteria

- [ ] `estimate` is monotonic as content grows.
- [ ] A cut never separates `tool_calls` from their `tool` results.
- [ ] After compaction the message list shrinks and begins with the system prompt.
- [ ] A failing summariser triggers truncation, not an error.
- [ ] `/context` shows numbers consistent with the estimate.
- [ ] Compaction does not run below the threshold.

## Tests

- `context::tests::estimate_grows_with_content`
- `context::tests::cut_preserves_tool_pairs`
- `context::tests::keeps_recent_window`
- `context::tests::fallback_truncates_at_safe_boundary`
- `context::tests::below_threshold_is_noop`
- `tests/compact_mock.rs`: mock provider returns a summary; assert the result.

## Out of scope

- Vector retrieval of old messages.
- Per-model tokenizer integration.
