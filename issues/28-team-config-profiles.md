# Add layered configuration and team profiles

**Product:** General Bots Vibe CLI
**Priority:** P3
**Type:** feature
**Depends on:** 01, 05, 25

## Problem

Configuration is a single project file. Teams cannot share permission policies,
formatter rules or model choices without copying files by hand, and there is no
way to see where an effective value came from.

## Goal

Merge configuration from several layers with a documented precedence, support a
shared team profile, and explain the effective result.

## Layers (lowest to highest precedence)

1. Built-in defaults.
2. User layer: `$VIBE_CONFIG_DIR/config.json` (default `~/.config/vibe/config.json`).
3. Team layer: `team.profile` path from the user layer, or `VIBE_TEAM_PROFILE`
   (a path or `https://` URL).
4. Project layer: `.vibe/config.json`.
5. Environment overrides (`VIBE_*`).
6. CLI flags.

Merge rules:

- Objects merge recursively.
- Arrays replace wholesale, except `providers` and `permissions.allow.paths`
  which append and de-duplicate.
- `null` removes a value from lower layers.
- Unknown keys are preserved but ignored, and listed by `config explain`.

## Team profile

A team profile is the same schema with an added header:

```json
{
  "profile": { "name": "acme-rust", "version": 3, "updated": "2026-12-01" },
  "permissions": { "edit": "ask", "shell": "ask" },
  "formatters": [ ... ],
  "models": { "override": { ... } }
}
```

- When fetched over HTTPS, require `VIBE_TEAM_PROFILE_SHA256` and verify the body
  before parsing. Refuse on mismatch.
- Cache the last valid profile under `.vibe/cache/team-profile.json` and use it
  offline with a warning when the fetch fails.
- Never place secrets in a team profile; keys come from environment variables.

## Commands

- `vibe config explain <key>` prints the effective value and the layer that won.
- `vibe config layers` prints each layer path and whether it was loaded.
- `vibe config validate` parses every layer and reports the first error per file.
- `/config` shows a summary in the TUI.

## Files to create / change

- `src/config/layers.rs`: layer loading, deep merge, provenance tracking.
- `src/config/mod.rs`: replace the single-file loader.
- `src/cli.rs`: `config` subcommands.
- `src/app.rs`: `/config`.
- `docs/configuration.md`: full precedence table and examples.

## Acceptance criteria

- [ ] Project values override team values, which override user values.
- [ ] Arrays append only for the documented keys and never duplicate entries.
- [ ] `null` removes an inherited value.
- [ ] A checksum mismatch refuses the fetched profile.
- [ ] Offline use falls back to the cached profile with a warning.
- [ ] `config explain` names the winning layer for a nested key.
- [ ] No layer can introduce a secret into logs.

## Tests

- `config::tests::deep_merge_objects`
- `config::tests::arrays_replace_by_default`
- `config::tests::provider_array_appends_unique`
- `config::tests::null_removes_value`
- `config::tests::provenance_reports_winner`
- `config::tests::checksum_mismatch_refused`
- `config::tests::offline_uses_cache`

## Out of scope

- Single sign-on.
- Remote policy administration.
- Encrypted team profiles.
