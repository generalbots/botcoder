# Add user-defined slash commands

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 01, 16 (skills share frontmatter parsing)

## Problem

Slash commands are hardcoded in Rust. Teams cannot define reusable prompts,
checklists or workflows without a code change.

## Goal

Load command definitions from disk and expand them into prompts, with argument
substitution and optional per-command agent/model selection.

## Layout

```
.vibe/commands/
  review.md
  fix-issue.md
```

Format:

```markdown
---
description: Review the current diff for correctness and tests.
agent: reviewer
model: inherit
---
Review the following change. Focus on correctness, error handling and tests.

$ARGUMENTS
```

- `description` is required and capped at 200 characters.
- `agent` is optional; when set, the command runs through the subagent runner
  from the subagents issue. If it is unknown, fall back to the main agent with a
  warning.
- `model` is optional; `inherit` keeps the current model.
- Body is capped at 20,000 characters.

## Substitution

- `$ARGUMENTS` → the full argument string after the command name.
- `$1` … `$9` → positional arguments, shell-like splitting on whitespace with
  double-quote grouping. Missing positions expand to an empty string.
- `$$` → a literal `$`.
- Unknown `$NAME` sequences are left untouched.
- If the command body contains no `$ARGUMENTS` and arguments were supplied,
  append them after a blank line under `Arguments:`.

## Behaviour

- Typing `/review` in the TUI expands the prompt and submits it as a user turn.
- Built-in commands always win on name collisions; a warning lists the shadowed
  file.
- `/commands` lists name, description, agent and model.
- `/commands reload` re-reads the directory.
- A command may not invoke another command (no recursion).

## Files to create / change

- `src/commands.rs`: discovery, frontmatter, argument parser, expansion.
- `src/app.rs`: route unknown slash commands through the registry before
  reporting "unknown command"; add `/commands`.
- `src/prompt.rs`: optionally list command names (keep this short).

## Argument parser requirements

Implement a small tokenizer that supports:

- whitespace separation,
- single and double quotes,
- backslash escaping outside single quotes.

Do not add a shell-words dependency. Add focused tests for edge cases.

## Acceptance criteria

- [ ] `/review` expands the file body into a user message.
- [ ] `/fix-issue 42 "flaky login"` sets `$1=42`, `$2=flaky login`.
- [ ] `$ARGUMENTS` receives the raw remainder with original spacing preserved.
- [ ] Built-in names cannot be overridden.
- [ ] An unknown `agent` falls back to the main agent with a warning.
- [ ] `/commands` lists all loaded definitions.
- [ ] A command file with no frontmatter is rejected with a warning.

## Tests

- `commands::tests::parses_frontmatter_and_body`
- `commands::tests::substitutes_arguments`
- `commands::tests::handles_quotes_and_escapes`
- `commands::tests::builtin_wins_collision`
- `commands::tests::unknown_agent_falls_back`
- `commands::tests::rejects_oversize_body`

## Out of scope

- Commands that execute shell steps directly.
- Command chaining.
