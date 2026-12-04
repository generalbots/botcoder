# Add a permission engine with approvals and policies

**Product:** General Bots Vibe CLI
**Priority:** P0
**Type:** feature
**Depends on:** 01, 02

## Problem

Today the agent may overwrite files and run shell commands without asking. The
project-root check prevents path escapes but does not implement approval, deny
rules, or an audit trail.

## Goal

Gate every tool call through one policy engine that returns `Allow`, `Deny` or
`Ask`, with an interactive approval prompt, session-scoped "always allow", and an
append-only audit log.

## Policy file

`.vibe/config.json`:

```json
{
  "permissions": {
    "read": "allow",
    "edit": "ask",
    "shell": "ask",
    "network": "ask",
    "browser": "ask"
  },
  "allow": {
    "paths": ["src/**", "tests/**"],
    "commands": ["cargo check", "cargo test", "cargo fmt"]
  },
  "deny": {
    "paths": [".env", "**/*.pem", ".git/**"],
    "commands": ["rm -rf *", "git push *", "curl * | sh"]
  }
}
```

Rules:

- Categories: `read`, `edit`, `shell`, `network`, `browser`.
- Decision order: `deny` → `allow` → category default → `ask`.
- Glob grammar: `*` matches within one path segment, `**` matches across
  segments, `?` matches one character. Implement with a small hand-written
  matcher; do not add a dependency. Commands are matched against the full command
  string with the same grammar.
- Unknown category values fall back to `ask`.

## Approval prompt

When the engine returns `Ask`, the TUI shows a modal:

```
Allow shell command?
  cargo test
[y] once  [a] always this session  [n] deny  [esc] deny
```

- `Always` is stored in memory for the current session only. Never written to
  disk.
- Denied calls return `ToolResult { ok: false, output: "denied by policy" }`.
- The agent must continue, not crash, after a denial.

## Non-interactive modes

- `--yes`: treat `ask` as `allow` (still honours `deny`).
- `--read-only`: force `edit`, `shell`, `network`, `browser` to `deny`.
- `--json-events`: never prompt; treat `ask` as `deny` and emit a JSON event.

## Audit log

`.vibe/audit.jsonl`, one object per line:

```json
{"ts":"...","session":"...","turn":3,"tool":"execute_command",
 "summary":"cargo test","decision":"ask","resolved":"allow_once","ok":true}
```

- Never log full file contents or secrets.
- Redact values matching `(?i)(token|key|secret|password)` in the summary.

## Files to create / change

- `src/permissions.rs`: `Decision`, `Category`, `Policy`, `Engine::check`.
- `src/config.rs`: parse the `permissions`, `allow`, `deny` sections; all optional.
- `src/tools.rs`: `ToolContext` gains `permissions: Arc<Engine>`; every tool calls
  `check` before acting. `execute_command` is `shell`; `read_file`/`list_files`
  are `read`; writes are `edit`; future MCP calls are `network`.
- `src/app.rs`: approval events over the existing event channel.
- `src/ui.rs`: modal rendering and key handling (`y`, `a`, `n`, `esc`).
- `src/cli.rs`: new flags.

## Acceptance criteria

- [ ] `deny` always wins over `allow`.
- [ ] `--read-only` blocks every write and shell command.
- [ ] `--yes` never prompts but still blocks denied commands.
- [ ] "always" persists for the session and disappears after restart.
- [ ] Audit log has one line per attempted call, with no secret values.
- [ ] A denied tool does not stop the agent loop.
- [ ] `.env` is denied by default even with no config.

## Tests

- `permissions::tests::deny_beats_allow`
- `permissions::tests::glob_matches_nested_paths`
- `permissions::tests::command_glob_matches_full_line`
- `permissions::tests::read_only_denies_edits`
- `permissions::tests::defaults_are_ask_for_mutation`
- `permissions::tests::audit_redacts_secrets`

## Out of scope

- OS-level sandboxing.
- Per-user policy sharing.
