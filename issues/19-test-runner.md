# Add a test runner and verification loop

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 05 (permissions)

## Problem

The agent edits code and only sometimes runs tests, because that depends on the
model remembering to do it. Failures are not parsed, so the agent must read raw
output and guess.

## Goal

Detect the project's test command, run focused tests, parse failures into a
compact structure, and optionally run tests automatically after edits.

## Detection

Walk from the project root, stopping at the first match:

| Marker | Command |
|---|---|
| `Cargo.toml` | `cargo test -- --nocapture` |
| `package.json` with a `test` script | `npm test --` |
| `pyproject.toml` or `pytest.ini` | `python3 -m pytest -q` |
| `go.mod` | `go test ./...` |
| `Makefile` with a `test` target | `make test` |

Allow overrides in `.vibe/config.json`:

```json
{ "test": { "command": ["cargo", "test"], "timeout_secs": 300 } }
```

## Tool

```
run_tests(path?: string, filter?: string) -> string
```

- Runs the detected command with the project root as cwd.
- `filter` is passed using the ecosystem's native filter when known:
  `cargo test <filter>`, `pytest -k <filter>`, `npm test -- <filter>`,
  `go test -run <filter> ./...`.
- `path` narrows to a package directory when the marker exists there.
- Timeout defaults to 300s and is clamped to 900s.
- Output is captured and capped at 400 lines; the tail is preserved on overflow
  because failures are usually last.
- Exit code is reported; non-zero means `ok: false`.

## Failure parsing

Produce a compact summary when possible:

```
3 passed, 1 failed
FAILED tests/api.rs::rejects_bad_token
  assertion failed: status == 401
```

Support these patterns:

- Rust: lines with `FAILED` and `test result: FAILED`.
- pytest: `FAILED <path>::<name>` and the `short test summary`.
- Jest/Vitest: `✕ <name>` and `Tests: N failed`.
- Go: `--- FAIL: <name>`.

If parsing finds nothing, return the capped raw tail. Never fabricate a summary.

## Automatic verification

Config:

```json
{ "verify": "off" }
```

Allowed values: `off` (default), `after_edit`, `before_done`.

- `after_edit`: run the focused test command after every successful
  `write_file`/`edit_file`, filtered to the edited module when possible; append a
  one-paragraph result to the tool output.
- `before_done`: when the agent is about to finish a turn, run the tests once; if
  they fail, inject the failure as a user message and continue (max 2 retries).

## Commands

- `/test [filter]` runs tests immediately.
- `/test detect` prints the detected command.
- Status pane shows the last result: `tests: pass|fail|off`.

## Files to create / change

- `src/testrunner.rs`: detection, command building, output caps, parsers.
- `src/config.rs`: `test`, `verify`.
- `src/tools.rs`: register `run_tests`.
- `src/app.rs`: `/test`, verify hook.

## Acceptance criteria

- [ ] Detection picks the right command for each marker fixture.
- [ ] Overrides replace detection.
- [ ] A passing run reports `ok: true` and a summary.
- [ ] A failing run reports `ok: false`, the failing test name and the tail.
- [ ] `before_done` retries at most twice and then finishes with a failure note.
- [ ] Timeout kills the process and reports it.
- [ ] No test command runs without passing the permission engine.

## Tests

- `testrunner::tests::detects_cargo`
- `testrunner::tests::detects_package_json_script`
- `testrunner::tests::override_wins`
- `testrunner::tests::parses_rust_failure`
- `testrunner::tests::caps_tail`
- `tests/testrunner_mock.rs`: shell script fixture prints a failure and exits 1.

## Out of scope

- Coverage reports.
- Parallel sharding.
- Installing test dependencies.
