# Add Plan and Build execution modes

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 05 (permissions)

## Problem

The agent can start editing immediately, even when the user only asked for an
investigation or a plan. There is no enforced read-only mode and no hand-off from
a written plan to execution.

## Goal

Two modes with a hard boundary enforced in the tool layer:

- **Plan** — reads and analyses only. Every mutating tool is denied.
- **Build** — normal execution subject to the permission engine.

## Mode semantics

| Capability | Plan | Build |
|---|---|---|
| `read_file`, `list_files` | allowed | allowed |
| `diagnostics` | allowed | allowed |
| `write_file`, `edit_file` | denied | policy |
| `execute_command` | only read-only commands from an allowlist | policy |
| `web_search` | allowed | allowed |
| `delegate` | child inherits plan | child inherits build |

The Plan allowlist for commands defaults to:
`cargo check`, `cargo metadata`, `cargo tree`, `git status`, `git diff`,
`git log`, `ls`, `find`, `rg`, `cat`, `wc`, `head`, `tail`.
Extend through `.vibe/config.json` `plan_mode.allowed_commands`.

## Entering and leaving

- `--plan` starts in Plan.
- `/plan [task]` switches to Plan; with a task it immediately asks the model to
  produce a plan.
- In Plan, the agent must write its plan to `.vibe/plans/<timestamp>.md`. Provide
  a dedicated tool `save_plan(content)` that writes only under `.vibe/plans/`,
  so no general write permission is needed.
- `/build` switches to Build after a confirmation that shows the plan path.
- The status bar always shows `PLAN` or `BUILD` in a distinct colour.

## Enforcement

- Add `Mode` to `ToolContext`; `permissions::Engine::check` receives the mode and
  returns `Deny` for mutations in Plan, with reason `plan mode is read-only`.
- Do not rely on the system prompt. The check must be code.
- A denied call returns a failed tool result and the loop continues.

## Files to create / change

- `src/mode.rs`: `Mode`, transitions, plan filename generation.
- `src/tools.rs`: `ToolContext { mode, .. }`; `save_plan` tool; command allowlist
  check for `execute_command` in Plan.
- `src/permissions.rs`: mode-aware `check`.
- `src/app.rs`: `/plan`, `/build`, mode in state, plan confirmation.
- `src/ui.rs`: mode badge and plan path in the status pane.
- `src/cli.rs`: `--plan`.
- `.gitignore`: ignore `.vibe/plans/`.

## Acceptance criteria

- [ ] In Plan, `write_file` and `edit_file` fail with a read-only reason.
- [ ] In Plan, `execute_command` refuses anything outside the allowlist.
- [ ] `save_plan` succeeds in Plan and only writes under `.vibe/plans/`.
- [ ] `/build` requires confirmation and then allows edits.
- [ ] The status bar reflects the current mode at all times.
- [ ] Mode survives a resumed session only if the session recorded it; otherwise
      default to Build.

## Tests

- `mode::tests::plan_denies_write`
- `mode::tests::plan_allows_allowlisted_command`
- `mode::tests::plan_rejects_other_commands`
- `mode::tests::save_plan_confined_to_directory`
- `mode::tests::build_allows_edit`

## Out of scope

- Multiple named plans per session.
- Automatic plan approval by a model.
