# Add mission mode and scheduled automation

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 03, 05, 10

## Problem

The CLI runs one interactive turn at a time. Long-running goals need a human to
keep saying "continue", and there is no way to run a task on a schedule.

## Goal

Two related capabilities:

1. **Mission mode** — a goal loop that keeps working until an independent judge
   says the goal is met or a budget is exhausted.
2. **Automation** — persisted jobs that run the agent headlessly on an interval
   or cron schedule.

## Part 1 — Mission mode

Command:

```
vibe run --goal "<definition of done>" [--max-turns 20] [--judge-model <id>]
```

Loop:

1. Run one normal agent turn towards the goal.
2. Call the judge model with a fixed prompt and the last turn's diff summary and
   tool outcomes.
3. Judge returns strict JSON:
   `{"done": bool, "reason": string, "next": string}`.
4. If `done`, stop with exit 0 and print the reason.
5. Otherwise append `next` as a user message and continue.
6. Stop at `max_turns` with exit 1 and print the last reason.
7. Any judge parse failure counts as `done: false` and appends a generic
   continuation; log the raw reply (redacted) to `.vibe/logs/mission.log`.

Requirements:

- Non-interactive: permission category `ask` becomes `deny` unless `--yes`.
- Every turn is persisted as a session.
- The final answer plus judge reason is printed to stdout.
- Ctrl+C stops after the current turn and exits 130.

## Part 2 — Automation

Config `.vibe/automations.json`:

```json
{
  "jobs": [
    {
      "name": "nightly-check",
      "trigger": { "type": "cron", "cron": "0 3 * * *" },
      "prompt": "Run the test suite and fix the first failure.",
      "provider": "default",
      "model": "inherit",
      "max_turns": 8,
      "enabled": true
    }
  ]
}
```

- `trigger` is `{ "type": "every", "every": "30m" }` or
  `{ "type": "cron", "cron": "<five fields>" }`.
- Implement a small duration parser (`15s`, `30m`, `2h`, `1d`) and a five-field
  cron matcher; no new dependency.
- Commands:
  - `vibe automate list`
  - `vibe automate add --name <n> --every 1h --prompt "..."`
  - `vibe automate remove <name>`
  - `vibe automate run <name>` (run once now)
  - `vibe daemon` (foreground scheduler; prints next run time per job)
- Each run writes `.vibe/logs/<job>-<timestamp>.log` and a session.
- Overlapping runs of the same job are skipped, not queued.
- A job failing does not stop the daemon.

## Files to create

```
src/mission.rs        # goal loop + judge parsing
src/automation/mod.rs # job model, store
src/automation/cron.rs
src/automation/duration.rs
src/automation/daemon.rs
```

## Acceptance criteria

- [ ] A mission stops when the judge returns `done: true`.
- [ ] A malformed judge reply does not stop the loop.
- [ ] `--max-turns` is enforced and reported.
- [ ] Cron and interval triggers compute the correct next run time.
- [ ] `vibe automate run <name>` executes once and writes a log.
- [ ] Overlapping runs are skipped with a log line.
- [ ] `vibe daemon` keeps running after a job error.
- [ ] No job can write outside the project root.

## Tests

- `mission::tests::parses_done_true`
- `mission::tests::malformed_judge_continues`
- `mission::tests::stops_at_max_turns`
- `automation::tests::duration_parses_units`
- `automation::tests::cron_matches_expected_minute`
- `automation::tests::overlap_is_skipped`
- `automation::tests::store_roundtrip`

## Out of scope

- Distributed scheduling.
- Running while the machine is off.
- A web dashboard for jobs.
