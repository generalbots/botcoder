# Add file-based skills

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 05 (permissions)

## Problem

Reusable domain instructions (migration rules, review checklists, release steps)
must be pasted into every prompt. There is no on-demand way to load specialised
instructions.

## Goal

Discover skills from disk, advertise their names and descriptions in the system
prompt, and let the model load the full instructions only when relevant.

## Layout

```
.vibe/skills/
  rust-migrations/
    SKILL.md
  release-checklist/
    SKILL.md
```

`SKILL.md` format:

```markdown
---
name: rust-migrations
description: Safely change public Rust APIs without breaking callers.
when_to_use: Renaming, moving or changing signatures of public items.
---
# Steps
1. ...
```

- `name` must match `[a-z0-9-]+` and be unique; duplicates are skipped with a
  warning.
- `description` and `when_to_use` are required and capped at 200 characters.
- The body is capped at 50,000 characters; larger skills are rejected.
- Parse frontmatter without a YAML dependency: a small `key: value` reader is
  sufficient; values may be quoted.

## Indexing

At startup, build an index and inject it into the system prompt as a compact list:

```
Skills (load with the load_skill tool):
- rust-migrations: Safely change public Rust APIs...
- release-checklist: ...
```

Cap the index at 40 skills; if more exist, list the first 40 and note the count.

## Tool

```
load_skill(name: string) -> string
```

- Returns the full body of `SKILL.md`, not the frontmatter.
- Unknown name returns `unknown skill: <name>` and the available names.
- The tool is always allowed (read-only) but still goes through the engine.

## Commands

- `/skills` lists name, description and path.
- `/skill <name>` prints the body in the conversation pane.
- `/skill reload` re-reads the directory (useful during a session).

## Files to create / change

- `src/skills.rs`: discovery, frontmatter parser, index rendering, body loader.
- `src/tools.rs`: `load_skill` built-in.
- `src/prompt.rs`: build the system prompt with the skill index appended.
- `src/app.rs`: `/skills`, `/skill`.

## Acceptance criteria

- [ ] A valid skill is discovered and appears in the system prompt index.
- [ ] `load_skill` returns the body without frontmatter.
- [ ] Duplicate names are skipped, first one wins, warning emitted.
- [ ] An oversized skill is rejected with a clear message.
- [ ] Skills missing a required field are rejected, not partially loaded.
- [ ] `/skills` and `/skill <name>` work.
- [ ] No skills directory means no behaviour change.

## Tests

- `skills::tests::parses_simple_frontmatter`
- `skills::tests::rejects_missing_description`
- `skills::tests::duplicate_names_first_wins`
- `skills::tests::caps_index_size`
- `skills::tests::body_excludes_frontmatter`

## Out of scope

- Skills with executable scripts.
- Remote skill installation.
