# Run formatters after edits

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 05 (permissions)

## Problem

The agent writes code in its own style. Nothing formats the result, so diffs are
noisy and formatting errors survive until a human runs a formatter.

## Goal

Run a configured formatter after every successful file edit, report failures, and
allow formatting on demand.

## Configuration

`.vibe/config.json`:

```json
{
  "formatters": [
    { "glob": "**/*.rs", "command": ["rustfmt", "--edition", "2021", "{file}"] },
    { "glob": "**/*.ts", "command": ["npx", "prettier", "--write", "{file}"] }
  ]
}
```

- `{file}` is replaced with the absolute path.
- Rules are evaluated in order; the first matching glob wins.
- An empty array disables formatting.
- A formatter that exits non-zero must not revert the edit; report the stderr tail.

## Behaviour

1. After `write_file` or `edit_file` succeeds, resolve the formatter for that path.
2. Run it with the project root as working directory, empty stdin, 30s timeout.
3. If it succeeds, append `formatted with <command>` to the tool result.
4. If it fails, append `formatter failed (exit N): <stderr tail>` and keep the
   original edit.
5. Never format files outside the project root.
6. Skip formatting in plan mode (no edits happen there anyway).

## Commands and flags

- `/format [path]` formats one file or every configured file that changed in the
  current session.
- `--no-format` disables formatting for the run.
- Status pane shows the last formatter result (`ok`, `failed`, `none`).

## Files to create / change

- `src/format.rs`: `Formatter`, `FormatterSet`, `select(path)`, `run(path)`.
- `src/config.rs`: parse the `formatters` array.
- `src/tools.rs`: call the formatter from `write_file`/`edit_file` through
  `ToolContext`.
- `src/app.rs`: `/format` command.
- `src/cli.rs`: `--no-format`.

## Acceptance criteria

- [ ] Editing a `.rs` file runs the configured formatter exactly once.
- [ ] A failing formatter leaves the edited content unchanged and reports the error.
- [ ] A file with no matching rule is untouched.
- [ ] `--no-format` skips every formatter.
- [ ] `/format <path>` works outside the agent loop.
- [ ] Formatter output never panics the CLI.

## Tests

- `format::tests::selects_first_matching_rule`
- `format::tests::substitutes_file_placeholder`
- `format::tests::failure_keeps_content`
- `format::tests::no_rule_means_noop`
- `tests/format_command.rs`: uses a shell script fixture that rewrites a file;
  assert the edit changed and the tool result mentions formatting.

## Out of scope

- Auto-detecting formatters for unconfigured languages.
- Formatting on save from the editor UI.
