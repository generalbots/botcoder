# Add cost-aware routing and quota tracking

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 14 (model catalog)

## Problem

Users with several providers must pick one manually. There is no per-provider
budget, no automatic fallback when a provider is rate-limited, and no record of
spend per day.

## Goal

Route each request through a policy that respects cost, capability requirements
and daily quotas, and falls back to the next eligible provider on failure.

## Configuration

`.vibe/config.json`:

```json
{
  "routing": {
    "mode": "manual",
    "daily_budget_usd": 2.0,
    "fallback": true,
    "requirements": { "tools": true, "vision": false },
    "prefer": ["cheap", "fast"],
    "quotas": {
      "provider-a": { "requests_per_day": 200 },
      "provider-b": { "requests_per_day": 50 }
    }
  }
}
```

- `mode`: `manual` (current behaviour) or `auto`.
- In `auto`, candidates are providers whose model satisfies `requirements` and
  whose estimated cost keeps the day under `daily_budget_usd`.
- Ordering: unknown price last; then lowest estimated cost; tie-break by the order
  in `prefer` (`cheap`, `fast`, `strong`).
- If no candidate fits the budget, return a clear error unless
  `allow_over_budget: true`.

## Usage ledger

`.vibe/usage.jsonl`, one line per request:

```json
{"ts":"...","provider":"default","model":"x","prompt":100,"completion":50,
 "cost_usd":0.0004,"ok":true,"status":200}
```

- On startup, load today's lines to compute spend and request counts.
- `/usage` shows per-provider: requests, tokens, cost, quota remaining.
- `/usage reset` archives the ledger to `.vibe/usage-<date>.jsonl` and starts a
  new one after confirmation.

## Fallback

On HTTP 429, 5xx, timeout or connection error:

1. Record the failure.
2. If `fallback` is true, try the next candidate once.
3. Never retry a 4xx other than 429.
4. Cap total attempts at 3.
5. Show one line per retry: `provider-a unavailable (429); trying provider-b`.

Do not fall back when the failure is an invalid request (400) or auth (401/403),
because another provider would just fail differently.

## Files to create / change

- `src/routing.rs`: candidate selection, budget check, ordering.
- `src/usage.rs`: ledger append/load, daily aggregation, quota checks.
- `src/llm/mod.rs`: wrap provider calls with the router.
- `src/app.rs`: `/usage`, routing mode display.
- `src/ui.rs`: daily spend in the status pane.

## Acceptance criteria

- [ ] `auto` picks the cheapest model that satisfies requirements.
- [ ] Unknown-price models sort last.
- [ ] A budget of 0 with no free candidate produces a clear error.
- [ ] A 429 falls back to the next provider exactly once.
- [ ] A 401 never triggers fallback.
- [ ] `/usage` totals match the ledger lines for today.
- [ ] Quota exhaustion removes a provider from candidates.

## Tests

- `routing::tests::cheapest_first`
- `routing::tests::unknown_price_last`
- `routing::tests::budget_excludes_candidate`
- `routing::tests::requirements_filter_vision`
- `usage::tests::daily_totals`
- `usage::tests::quota_remaining`
- `routing::tests::no_fallback_on_401`

## Out of scope

- Shared budgets across machines.
- Real-time provider price updates.
- Billing or invoicing.
