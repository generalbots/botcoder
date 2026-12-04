# Add release packaging and install scripts

**Product:** General Bots Vibe CLI
**Priority:** P2
**Type:** chore
**Depends on:** 01

## Problem

Users must have a Rust toolchain to try the CLI. There are no versioned binaries,
checksums or install instructions beyond `cargo run`.

## Goal

Produce reproducible release artifacts for Linux, macOS and Windows, with
checksums and a one-line install script.

## Artifacts per release

For each target:

- `vibe-<version>-<target>.tar.gz` (or `.zip` on Windows).
- Contains: `vibe` binary, `README.md`, `LICENSE`, `providers.example.json`,
  `.env.example`.
- A `SHA256SUMS` file covering every artifact.
- A changelog entry.

Targets:

- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`
- `x86_64-apple-darwin`
- `aarch64-apple-darwin`
- `x86_64-pc-windows-msvc`

Build with `cargo build --release --locked`. Strip symbols on Unix. Do not embed
machine-specific paths.

## Install script

`scripts/install.sh`:

- Detects OS and architecture.
- Downloads the matching artifact from the repository's release assets.
- Verifies the checksum before extracting.
- Installs to `${VIBE_INSTALL_DIR:-$HOME/.local/bin}`.
- Refuses to run as root.
- Prints the installed version and the PATH hint.

`scripts/install.ps1` mirrors the same behaviour on Windows.

Both scripts must support `--version <x.y.z>` and default to the latest release.
They must fail closed on checksum mismatch.

## CI workflow

`.github/workflows/release.yml` on tag push `v*`:

1. Run `cargo test --locked`.
2. Build the matrix.
3. Generate checksums.
4. Upload artifacts to the release.
5. Fail the release if any target fails.

Pin the Rust toolchain with `rust-toolchain.toml`.

## Acceptance criteria

- [ ] `cargo build --release --locked` works on a clean checkout.
- [ ] The archive contains exactly the documented files.
- [ ] `SHA256SUMS` verifies with `sha256sum -c`.
- [ ] `install.sh` installs the correct binary on Linux x86_64.
- [ ] A tampered archive is rejected.
- [ ] The install script refuses to run as root.
- [ ] `vibe --version` matches the release tag.

## Tests

- A shell test that builds a fake archive, computes a checksum, and asserts the
  installer rejects a modified file.
- `cargo test --locked` in CI.
- A packaging test that asserts required files are present in the staging dir.

## Out of scope

- Container images.
- Package-manager formulas.
- Code signing and notarization.
