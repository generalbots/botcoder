# Add a model catalog with capabilities and costs

**Product:** General Bots Vibe CLI
**Priority:** P1
**Type:** feature
**Depends on:** 01, 05

## Problem

The model list is whatever the endpoint returns. There is no local knowledge of
context window, output limit, image support, tool support or price, so the UI
cannot guide model choice and compaction cannot size the context.

## Goal

Ship a local catalog of known models, merge it with live provider data, expose
capabilities to the UI and the rest of the CLI, and let users override entries.

## Data model

```rust
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub provider: String,
    pub context_window: u32,
    pub max_output: u32,
    pub input_cost_per_million: f64,
    pub output_cost_per_million: f64,
    pub capabilities: Capabilities,
}

pub struct Capabilities {
    pub tools: bool,
    pub streaming: bool,
    pub vision: bool,
    pub reasoning: bool,
    pub json_mode: bool,
}
```

## Catalog source

- `src/llm/catalog.json`, embedded with `include_str!` and parsed once at startup.
- Entries are keyed by `provider/model` and also by bare model id.
- Unknown models get a conservative default:
  `context_window: 32000`, `max_output: 4096`, all capabilities `false` except
  `streaming`, costs `0.0`, and are marked `"unknown": true`.
- User overrides in `.vibe/config.json`:

```json
{
  "models": {
    "override": {
      "my-local-model": { "context_window": 131072, "capabilities": { "tools": true } }
    }
  }
}
```

Overrides merge field by field over the built-in entry.

## Merging live data

- `list_models` from a provider returns ids; each id is looked up in the catalog.
- `/models` shows: id, context, max output, tools, vision, cost, and a marker for
  `unknown` entries.
- Sorting: usable first (tools + context known), then alphabetical.

## Selection

- `/model <id>` validates against the merged list and warns on unknown ids.
- `/model` with no argument opens a filterable picker (type to filter, arrows to
  move, Enter to select, Esc to cancel).
- Selection updates `context_window` used by the compaction issue.

## Cost display

- After each turn, add the provider usage cost estimate to the session:
  `(prompt/1e6)*input_cost + (completion/1e6)*output_cost`.
- Status pane shows `session cost: $0.0000` when any cost is known.
- Never claim a price for `unknown` models; show `—`.

## Files to create / change

- `src/llm/catalog.rs`: load, merge, lookup, defaults.
- `src/llm/catalog.json`: at least 12 entries covering the providers already
  configured in `providers.example.json`.
- `src/config.rs`: `models.override`.
- `src/app.rs`: picker state, `/model` behaviour, cost accounting.
- `src/ui.rs`: model picker and cost line.
- `src/context.rs` (from the compaction issue): read `context_window` from here.

## Acceptance criteria

- [ ] Catalog parses at startup; a malformed file is a build-time test failure.
- [ ] Unknown model ids get conservative defaults and are marked unknown.
- [ ] Overrides merge without dropping other fields.
- [ ] `/models` output includes context, capabilities and cost.
- [ ] Selecting a model updates the compaction window.
- [ ] Cost is `—` for unknown models and numeric otherwise.
- [ ] No network call is required to render the catalog.

## Tests

- `catalog::tests::parses_embedded_catalog`
- `catalog::tests::unknown_defaults_are_conservative`
- `catalog::tests::override_merges_fields`
- `catalog::tests::lookup_by_full_and_bare_id`
- `catalog::tests::cost_estimate_math`

## Out of scope

- Downloading an updated catalog from the network.
- OAuth or account-based model access.
