# Desktop and mobile

The desktop launcher starts the local server and opens the bundled progressive
web app in the system browser. The agent, tools, sessions and permissions stay in
the CLI server; shells never reimplement them.

## Build and run

```bash
cargo build --release --manifest-path desktop/Cargo.toml
VIBE_BIN=./target/release/vibe ./desktop/target/release/vibe-desktop
```

Options: `--port <PORT>` and `--token <TOKEN>` (passed through to `vibe serve`).

## Mobile

`vibe serve --allow-remote` (behind your own TLS proxy) serves an installable PWA
at `/` with `/manifest.json` and `/icon.svg`. It can read sessions and send
messages; file editing is not exposed on mobile.

## Smoke checklist

Desktop:
- [ ] Window/browser opens at the server URL.
- [ ] Session list loads with a token.
- [ ] Creating a session persists under `.vibe/sessions`.
- [ ] Closing the launcher stops the server it started.

Mobile:
- [ ] Page is installable.
- [ ] Session list and composer work.
- [ ] Offline banner appears when the server is unreachable.
