# Add subagents with isolated context

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 05, 08-adjacent provider work

## Problem

Every task runs in one conversation with one context window. Large
investigations fill the context, and independent subtasks cannot run in parallel.

## Goal

Allow the main agent (and the user) to delegate a self-contained task to a child
agent with its own message history, its own tool loop and a bounded budget. The
child returns a single text result; the parent never receives the child's full
transcript.

## Agent definitions

`.vibe/agents/<name>.md`:

```markdown
---
name: reviewer
description: Reviews a diff for correctness and missing tests.
tools: read_file, list_files, diagnostics
model: inherit
max_steps: 6
---
You are a focused code reviewer. Report issues by severity. Do not edit files.
```

- `tools` is an allowlist; `*` means every built-in tool.
- `model: inherit` uses the parent model; otherwise the value is a model id.
- `max_steps` defaults to 8 and is capped at 20.
- Files without frontmatter are rejected with a one-line warning.

## Model-facing tool

Expose one tool to the main agent:

```
delegate(task: string, agent?: string, max_steps?: number) -> string
```

- The child starts with a system prompt built from the agent definition plus a
  summary of the project root.
- The child may call only its allowlisted tools. It may not call `delegate`
  (depth limit 1).
- The child's final assistant text is returned as the tool result, capped at
  8,000 characters with a truncation marker.
- On child failure or budget exhaustion, return `delegation failed: <reason>`.

## User-facing command

- `/agent <name> <task>` runs a delegation from the TUI and streams the child's
  progress into the tool pane.
- `/agents` lists available definitions with description and tool allowlist.

## Concurrency

- Config `max_parallel_agents` (default 4).
- A semaphore bounds concurrent children. Queued children show `queued`.
- Each child has its own token/time budget; one failure never cancels siblings.

## Files to create / change

- `src/agents/mod.rs`: `AgentDefinition`, loader, validation.
- `src/agents/runner.rs`: child loop, budget, tool filtering, result capture.
- `src/tools.rs`: register `delegate` as a built-in tool bound to the runner.
- `src/app.rs`: `/agent`, `/agents`.
- `src/prompt.rs`: document `delegate` for the main agent.

## Acceptance criteria

- [ ] A `.vibe/agents/reviewer.md` definition loads and appears in `/agents`.
- [ ] `delegate` runs a child that can read files but not edit them when its
      allowlist excludes writes.
- [ ] Recursive delegation is refused with a clear message.
- [ ] Six simultaneous delegations queue and complete without interleaving output.
- [ ] Child output is capped and the parent context grows by one tool result only.
- [ ] A child that fails returns an error string and does not abort the parent.

## Tests

- `agents::tests::parses_frontmatter`
- `agents::tests::rejects_recursive_tool`
- `agents::tests::tool_allowlist_enforced`
- `agents::tests::caps_output`
- `tests/delegate_mock.rs`: mock provider returns a tool call then a final answer;
  assert the parent receives only the final text.

## Out of scope

- Nested delegation beyond depth 1.
- Persisting child transcripts as sessions.
