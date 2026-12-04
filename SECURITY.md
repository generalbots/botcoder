# Security Policy

**General Bots Vibe CLI** is an MIT-licensed terminal coding agent. It runs on the
user's machine, reads and edits files under a chosen project root, executes
permission-gated shell commands, calls a configured model provider, and exposes
an optional loopback HTTP API.

This document states the policy and the continuous gates. It never records
credentials, provider keys, host addresses, or private operator data. The
enforcement lives in `.github/workflows/ci.yml`, `.github/workflows/security.yml`,
`.github/workflows/codeql.yml`, `deny.toml`, `.gitleaks.toml`, and Dependabot.

---

## Reporting a Vulnerability

Use a private GitHub security advisory on `generalbots/botcoder` or write to
**security@generalbots.org**. Do not open a public issue for an unpatched
vulnerability. We aim to acknowledge within three business days.

Include:

- the affected version or commit;
- the component (CLI, HTTP API, installer, provider adapter, tool, or CI);
- a minimal reproduction and the observed impact;
- whether the issue needs local access, a malicious project, or a malicious
  provider response.

Do not test against third-party systems or real customer data. Do not attach
live credentials, private keys, or `.env` contents. Redact tokens and hostnames.

---

## Supported Versions

Security fixes land on `main` and are released from version tags. The current
line is `0.3.x`. There is no long-term-support branch.

The CLI, the desktop launcher, the HTTP API, the installer scripts, and the
generated SDK clients are in scope. Third-party model providers, language
servers, browser drivers, and package registries are outside our control; report
those upstream as well.

---

## Threat Model

The primary security boundaries are:

1. **Project-root confinement.** Path tools resolve inside the configured root.
   `..` escapes, absolute paths outside the root, and sensitive files such as
   `.env`, `*.pem`, `*.key`, and `.git/**` are denied by default.
2. **Permission engine.** Every side-effecting tool passes through
   `ToolContext::gate`; `deny` wins over `allow`, and `ask` opens the per-call
   approval modal. `--read-only` blocks edit, shell, network and browser.
3. **Command execution.** Shell commands are permission-gated, run in the project
   root, use a timeout, never inherit stdin, and are appended to the redacted
   audit log.
4. **Provider credentials.** Keys come from environment variables or git-ignored
   configuration. They are never printed, logged, committed, or included in
   session files or SDK output.
5. **HTTP API.** The server binds to loopback by default, requires a bearer token
   for every `/api/*` route except `/health`, refuses a non-loopback bind without
   `--allow-remote`, and allows one in-flight turn per session.
6. **Release artifacts.** Release binaries are built by CI from a tag, published
   with `SHA256SUMS`, and installed only after the checksum matches.

Out of scope for this policy: OS-level sandboxing, a compromised local account,
a malicious model provider beyond the documented wire handling, and physical or
social engineering.

---

## Automated Gates

| Gate | Where | Blocks on |
|---|---|---|
| full test suite | `.github/workflows/ci.yml` | failing unit, integration, SDK, installer or desktop check |
| macOS / Windows / Linux matrix | `.github/workflows/ci.yml` | compile or test failure on any supported OS |
| cargo-deny | `.github/workflows/ci.yml` | advisory, yanked crate, license, or source violation |
| cargo-audit | `.github/workflows/ci.yml` | RustSec advisory outside `deny.toml` |
| secret scan | `.github/workflows/security.yml` | credential hit in the full history |
| SBOM | `.github/workflows/security.yml` | inventory generation failure |
| dependency review | `.github/workflows/security.yml` | new moderate-or-worse dependency risk on a pull request |
| CodeQL | `.github/workflows/codeql.yml` | Rust security finding |
| release checksums | `.github/workflows/release.yml` | missing or mismatched `SHA256SUMS` |

Run the same local checks before opening a pull request:

```bash
cargo fmt --all -- --check
cargo check --all-targets --locked
cargo test --locked
cargo deny check advisories bans licenses sources
python3 scripts/gen_sdk.py --check
PYTHONPATH=sdk/python python3 -m unittest discover -s sdk/python/tests
node --experimental-strip-types sdk/typescript/test/client.test.mjs
bash -n scripts/install.sh
cargo build --locked --manifest-path desktop/Cargo.toml
```

A red gate blocks the merge. Do not merge around it, and do not weaken a test,
an allowlist, or a permission rule to make a gate green.

---

## Dependency Policy

- `Cargo.lock` is tracked for the application crate and the desktop crate.
- Licenses: MIT project policy. GPL-family crates must not be linked. The
  allowlist lives in `deny.toml`; adding a license is a reviewed change.
- Security-sensitive dependencies use exact versions where practical.
- New dependencies need a written reason, a lockfile update, and a passing
  audit. Prefer the standard library for small helpers.
- Dependabot opens grouped weekly updates for Cargo and GitHub Actions. Security
  updates are not grouped, so they can merge quickly.
- SBOMs are generated in CI and kept as artifacts; they are never committed.
- Release binaries are built from committed code with `--locked`.

### Accepted residual risk

| Risk | Why accepted | Review |
|---|---|---|
| Release assets are checksummed but not signed | An attacker able to replace the release asset can replace its checksum too. Compensating control: tag-only CI build, protected release environment, and review before publishing. Candidate fix: `cosign sign-blob` plus provenance. | next release review |
| No OS-level sandbox | The CLI is a local developer tool by design; the permission engine and root confinement are the product boundary. OS sandboxing is a separate feature. | quarterly |
| External language servers, browser drivers and release runners | We implement and test the protocol client, not the third-party binary. A compromised external binary is outside the CLI boundary. | quarterly |
| `before_done`/`after_edit` commands execute project test commands | They are permission-gated and visible in the audit log; the user chooses the project and test command. | quarterly |

---

## Credential Hygiene

- Never commit a token, key, password, `.env`, `providers.json`, or `.vibe/`.
- Provider keys belong in environment variables or git-ignored files.
- `/connect` writes the key only to `.vibe/providers.json`, which is git-ignored;
  it is never echoed to the transcript. The file is created with mode `0600`.
- The audit log stores paths and commands only, after redaction of values that
  look like `token`, `key`, `secret`, or `password`.
- The HTTP server token is generated per run when omitted; never log it in a
  shared transcript.
- Plugin processes receive a cleared environment plus `PATH` and only the `env`
  entries explicitly listed in `.vibe/plugins.json`.
- If a credential is exposed: revoke it at the provider, issue a replacement,
  verify the old value is dead, and only then update local configuration.
  Rewriting git history is not a fix.

---

## Release Integrity

- A release is produced by `.github/workflows/release.yml` from a `v*` tag.
- The test job must pass before the build matrix starts.
- Linux, macOS and Windows assets are built in CI; no developer publishes a
  locally built binary as a release.
- The release publishes `SHA256SUMS`; `scripts/install.sh` refuses a missing or
  mismatched checksum.
- The release includes `vibe`, `README.md`, `LICENSE`,
  `providers.example.json`, and `.env.example`.
- A release note states the version, the supported platforms, and any known
  limitation from `STATUS.md`.
- Installed binaries must match the pushed tag. Rollback copies belong outside
  the repository.

---

## CI and Repository Configuration

- Workflows run on `push` to `main`, `pull_request` to `main`, a weekly schedule,
  and manual dispatch where appropriate.
- Workflow permissions default to `contents: read`; `security-events: write` is
  granted only to SARIF upload jobs.
- `pull_request_target` is not used.
- Concurrency groups cancel superseded runs.
- The release workflow is tag-only and uses the repository `GITHUB_TOKEN` to
  publish assets.
- Branch protection should require review, passing CI, and no force-push on
  `main`. That is a repository setting, not a file in this tree.

---

## Maintenance Cadence

| When | Action |
|---|---|
| every push / PR | CI matrix, cargo-deny, cargo-audit, tests, formatting, SDK check |
| daily | secret scan, CodeQL, advisory schedule |
| weekly | triage Dependabot and security advisories; review new OSV entries |
| monthly | review open CodeQL/dependency alerts; check release signatures and SBOM retention |
| quarterly | review this policy, residual risks, permissions defaults and dependency surface |
| every release | run the full gate, build from the tag, verify checksums, publish the SBOM |

---

## Coordinated Disclosure

| Stage | Target |
|---|---|
| Acknowledgement | ≤ 3 business days |
| Triage and severity | ≤ 10 business days |
| Fix and advisory draft | before the embargo ends |
| Public disclosure | 90 days after acknowledgement, unless extended in writing |

Reporters are credited in the advisory. There is no paid reporting programme.

---

## Known Gaps

- No code signing yet; checksums are not a signature.
- No DAST or fuzzing gate in this repository yet.
- Windows and macOS installer internals are compiled in CI but not
  notarized/signed in this repository.
- Real provider endpoints, language servers and browser drivers are exercised
  through local fixtures, not against production services.

These gaps are tracked honestly; they are not claims of coverage.
