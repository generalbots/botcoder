# Add configurable themes and keybindings

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** feature
**Depends on:** 01

## Problem

Colours and keys are hardcoded in `src/ui.rs` and `src/tui.rs`. Users cannot adapt
contrast, colour-blind palettes or keyboard layout, and there is no way to see or
change the bindings.

## Goal

Introduce a theme abstraction and a keybind map loaded from configuration, with
sane defaults, validation and conflict detection.

## Theme model

```rust
pub struct Theme {
    pub name: String,
    pub background: Color,
    pub foreground: Color,
    pub accent: Color,
    pub user: Color,
    pub assistant: Color,
    pub tool: Color,
    pub error: Color,
    pub muted: Color,
    pub border: Color,
    pub mode_plan: Color,
    pub mode_build: Color,
}
```

Presets: `dark` (default), `light`, `high-contrast`, `mono`.

Selection:

```json
{ "theme": "dark" }
```

- `/theme` lists presets and the active one.
- `/theme <name>` switches immediately; an unknown name lists valid options.
- A custom theme may be defined under `"themes": { "<name>": { ... } }` with hex
  colours (`#rrggbb`); invalid values fall back to `dark` with a warning.

## Keybind model

```json
{
  "keybinds": {
    "quit": ["q"],
    "edit": ["i", "enter"],
    "send": ["enter"],
    "cancel": ["esc"],
    "scroll_up": ["up", "k"],
    "scroll_down": ["down", "j"],
    "scroll_page_up": ["pageup"],
    "scroll_page_down": ["pagedown"],
    "scroll_top": ["home"],
    "scroll_bottom": ["end"],
    "tool_pane_up": ["w"],
    "tool_pane_down": ["s"],
    "toggle_plan": ["ctrl+p"]
  }
}
```

- Key syntax: single characters, `up`, `down`, `left`, `right`, `pageup`,
  `pagedown`, `home`, `end`, `enter`, `esc`, `tab`, `backspace`, `delete`, and
  `ctrl+<char>`.
- A key may be bound to at most one action; duplicates are a configuration error
  reported at startup with the offending key.
- Missing actions use the defaults above.
- In editing mode, printable characters always go to the input buffer; only
  `enter`, `esc`, `backspace` and `ctrl+<char>` are treated as bindings.

## Files to create / change

- `src/theme.rs`: `Theme`, presets, hex parsing, lookup.
- `src/keybind.rs`: `Action`, parser, `Bindings::resolve(code)`, conflict check.
- `src/ui.rs`: replace every hardcoded `Color::` with `app.theme.*`.
- `src/tui.rs`: resolve keys through `Bindings` instead of `match code`.
- `src/config.rs`: parse `theme`, `themes`, `keybinds`.
- `src/app.rs`: `/theme`, theme and bindings in state.

## Acceptance criteria

- [ ] All rendering uses the theme; no hardcoded colours remain in `ui.rs`.
- [ ] `/theme light` changes the UI immediately.
- [ ] An invalid hex colour logs a warning and keeps the previous theme.
- [ ] Duplicate keybinds stop startup with a clear message naming the key.
- [ ] Remapping `scroll_up` to `k` works.
- [ ] Editing mode still inserts printable characters.
- [ ] Defaults are restored when config omits sections.

## Tests

- `theme::tests::parses_hex_colours`
- `theme::tests::invalid_hex_falls_back`
- `theme::tests::preset_lookup`
- `keybind::tests::parses_ctrl_combo`
- `keybind::tests::detects_conflict`
- `keybind::tests::defaults_when_empty`
- `keybind::tests::editing_mode_ignores_printable_bindings`

## Out of scope

- Mouse support.
- 256-colour or truecolour mode negotiation.
- Importing themes from other tools.
