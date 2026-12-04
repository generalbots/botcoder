# Add git-aware tools and review commands

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 05 (permissions), 19 (test runner optional)

## Problem

The agent can change files but cannot see the repository state, inspect a diff,
stage a change or write a commit. Users must leave the CLI to do all of that.

## Goal

Provide read-first git tools plus narrowly scoped write operations, all behind
the permission engine and a strict safety policy.

## Tools

| Tool | Category | Behaviour |
|---|---|---|
| `git_status()` | read | branch, ahead/behind, changed files (porcelain) |
| `git_diff(path?, staged?)` | read | unified diff, capped at 800 lines |
| `git_log(count?)` | read | one-line log, max 20 |
| `git_stage(paths)` | edit | `git add -- <paths>` |
| `git_commit(message)` | edit | commit staged changes only |
| `git_branch(name)` | edit | create and switch, refuses existing |
| `git_pr()` | network + edit | runs the configured PR command |

- All commands run through `tokio::process::Command` with a 30s timeout.
- Use `--no-pager` and `-c color.ui=false` for deterministic output.
- Refuse to operate when `.git` is missing: return `not a git repository`.
- `git_commit` refuses when nothing is staged, and refuses an empty message.

## Safety rules

- Never run `git push` to the default branch (`main`/`master`). Detect it with
  `git symbolic-ref refs/remotes/origin/HEAD`, falling back to `main` then
  `master`.
- Never run `git reset --hard`, `git clean -fd`, or force-push from a tool.
- `git_pr` uses a user-configured command template:

```json
{ "git": { "pr_command": ["gh", "pr", "create", "--fill"] } }
```

  If no template is configured, the tool returns a message explaining how to set
  it. Do not guess.
- Commit messages are passed with `-m` as a single argument, never through a
  shell.
- Refuse to commit files matching `deny.paths` from the permission policy.

## Commit message style

When the user runs `/commit` without a message, draft one from staged changes:

- Read `git log -n 20 --format=%s`.
- Detect the dominant prefix style (`feat:`, `fix:`, `chore:` …) and use it.
- Compose `"<type>: <short imperative summary>"`, max 72 characters.
- Show the message and ask for confirmation before committing.

## Commands

- `/status`
- `/diff [path]`
- `/commit [message]`
- `/branch <name>`
- `/pr`

## Files to create / change

- `src/git.rs`: command wrapper, parsing, safety checks, style detection.
- `src/tools.rs`: register the tools.
- `src/config.rs`: `git.pr_command`.
- `src/app.rs`: slash commands and confirmations.
- `src/ui.rs`: branch and dirty marker in the status pane.

## Acceptance criteria

- [ ] `git_status` reports branch and changed files in a temporary repo.
- [ ] `git_diff` is empty for a clean tree and non-empty after an edit.
- [ ] `git_stage` stages only the given paths.
- [ ] `git_commit` refuses with nothing staged.
- [ ] Pushing to the default branch is impossible through any tool.
- [ ] Force-push and hard reset are never constructed.
- [ ] `/commit` drafts a message using the repository's style and asks first.
- [ ] `/pr` without configuration explains the required setting.

## Tests

- `git::tests::parses_porcelain_status`
- `git::tests::detects_default_branch`
- `git::tests::refuses_empty_commit`
- `git::tests::refuses_denied_paths`
- `git::tests::drafts_message_with_detected_style`
- `tests/git_flow.rs`: init a temp repo, write a file, stage, commit, assert log.

## Out of scope

- Merge conflict resolution.
- Rebasing.
- Managing remotes.
