# Rebrand the CLI as General Bots Vibe CLI

**Product:** General Bots Vibe CLI
**Priority:** P0 (everything else references this name)
**Type:** chore + feature

## Goal

Ship the product under its real name, with a stable binary, config directory and
environment prefix, without breaking existing checkouts.

## Required outcome

- Binary name: `vibe`.
- Compatibility binary: `botcoder` (same entry point, prints a deprecation note on stderr).
- User-facing name: `General Bots Vibe CLI`.
- Config directory: `.vibe/` in the project root.
- Environment prefix: `VIBE_`.
- Version string comes from `CARGO_PKG_VERSION`; never hardcode it.

## Resolution order (must be tested)

For provider configuration:

1. `$VIBE_CONFIG_DIR/providers.json` when `VIBE_CONFIG_DIR` is set.
2. `./.vibe/providers.json`.
3. `./providers.json` (legacy, still supported).
4. Environment variables `VIBE_LLM_URL` / `VIBE_LLM_KEY` / `VIBE_LLM_MODEL`.
5. Legacy `LLM_URL` / `LLM_KEY` / `LLM_MODEL`.

Project root resolution:

1. `--project <path>` CLI flag.
2. `config.project_root` from the config file.
3. `VIBE_PROJECT_PATH`.
4. Legacy `PROJECT_PATH`.
5. Current directory.

## CLI surface

Implement a small manual parser in `src/cli.rs` (no new dependency):

```
vibe [OPTIONS]
  --project <PATH>
  --provider <NAME>
  --model <NAME>
  --plan                 start in plan mode
  --resume [ID]           resume the most recent session, or the given id
  --list-sessions
  --version
  --help
```

Unknown flags must print an error and a short usage line, then exit with code 2.
`--help` exits 0 and prints to stdout.

## Files to change

- `Cargo.toml`: set `description`, keep `[lib] name = "botcoder"`, add two binaries:
  - `[[bin]] name = "vibe" path = "src/main.rs"`
  - `[[bin]] name = "botcoder" path = "src/bin/botcoder.rs"`
- `src/bin/botcoder.rs`: prints `botcoder is now vibe` to stderr, then calls `botcoder::run_cli()`.
- `src/cli.rs`: `Args` struct + `parse(std::env::args())` + unit tests.
- `src/lib.rs`: `pub mod cli;` and `pub fn run_cli() -> Result<(), Box<dyn Error>>`.
- `src/config.rs`: add the resolution order above, expose `config_dir()` and `project_path()`.
- `src/app.rs`, `src/tui.rs`, `src/ui.rs`, `src/prompt.rs`: replace user-facing brand strings.
- `README.md`, `CHANGELOG.md`, `.env.example`: new name and paths.

## Acceptance criteria

- [ ] `cargo build --bins` produces `target/debug/vibe` and `target/debug/botcoder`.
- [ ] `vibe --version` prints `General Bots Vibe CLI <version>`.
- [ ] `vibe --help` prints every flag above and exits 0.
- [ ] `vibe --unknown` exits 2 and never enters the TUI.
- [ ] A checkout with only `providers.json` still works unchanged.
- [ ] `.vibe/providers.json` takes precedence over `providers.json`.
- [ ] `cargo test` passes, including new CLI parsing tests.

## Tests to add

- `cli::tests::parses_project_and_provider`
- `cli::tests::rejects_unknown_flag`
- `cli::tests::version_flag`
- `config::tests::prefers_dot_vibe_directory`
- `config::tests::falls_back_to_legacy_providers_file`

## Out of scope

- Renaming the Cargo package or the remote repository.
- Publishing binaries.
