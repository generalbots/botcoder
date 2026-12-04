#!/usr/bin/env python3
"""Publish the markdown files in issues/ to the repository's issue tracker.

Usage:
    GITHUB_TOKEN=... python3 scripts/file_issues.py
    python3 scripts/file_issues.py --dry-run

The token is read from GITHUB_TOKEN or GH_TOKEN and is never printed.
Existing issues with the same title are skipped, so the script is safe to
re-run after adding or editing files.
"""

from __future__ import annotations

import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ISSUE_DIR = ROOT / "issues"
DEFAULT_REPO = "generalbots/botcoder"
API = "https://api.github.com"
DRY_RUN = "--dry-run" in sys.argv


def fail(message: str, code: int = 1) -> None:
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(code)


def token() -> str:
    value = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if not value and not DRY_RUN:
        fail(
            "no credentials. Set GITHUB_TOKEN (repo scope) or GH_TOKEN, "
            "or run with --dry-run to validate locally."
        )
    return value or ""


def request(method: str, path: str, auth: str, payload: dict | None = None):
    data = json.dumps(payload).encode() if payload is not None else None
    req = urllib.request.Request(API + path, data=data, method=method)
    req.add_header("Accept", "application/vnd.github+json")
    req.add_header("User-Agent", "vibe-issue-filer")
    req.add_header("X-GitHub-Api-Version", "2022-11-28")
    if auth:
        req.add_header("Authorization", f"Bearer {auth}")
    if data is not None:
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=30) as response:
            body = response.read().decode()
            return response.status, json.loads(body) if body else None
    except urllib.error.HTTPError as error:
        body = error.read().decode(errors="replace")
        return error.code, body
    except urllib.error.URLError as error:
        fail(f"network error: {error.reason}")


def parse_issue(path: Path) -> tuple[str, str]:
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    title = None
    body_start = 0
    for index, line in enumerate(lines):
        if line.startswith("# "):
            title = line[2:].strip()
            body_start = index + 1
            break
    if not title:
        fail(f"{path.name}: missing '# Title' heading")
    body = "\n".join(lines[body_start:]).strip()
    if len(body) < 80:
        fail(f"{path.name}: body is too short to be useful")
    return title, body


def existing_titles(repo: str, auth: str) -> set[str]:
    titles: set[str] = set()
    page = 1
    while True:
        status, payload = request(
            "GET",
            f"/repos/{repo}/issues?state=all&per_page=100&page={page}",
            auth,
        )
        if status != 200:
            fail(f"cannot list issues ({status}): {payload}")
        if not isinstance(payload, list) or not payload:
            break
        for issue in payload:
            titles.add(normalize(issue.get("title", "")))
        if len(payload) < 100:
            break
        page += 1
    return titles


def normalize(title: str) -> str:
    return re.sub(r"\s+", " ", title.strip().lower())


def main() -> None:
    if not ISSUE_DIR.is_dir():
        fail("issues/ directory not found")

    files = sorted(ISSUE_DIR.glob("*.md"))
    if not files:
        fail("no issue files found")

    repo = os.environ.get("VIBE_ISSUE_REPO", DEFAULT_REPO)
    auth = token()
    seen = existing_titles(repo, auth) if auth else set()

    created = []
    for path in files:
        title, body = parse_issue(path)
        key = normalize(title)

        if key in seen:
            print(f"skip  {path.name}: already filed")
            continue

        if DRY_RUN:
            print(f"valid {path.name}: {title} ({len(body)} chars)")
            continue

        status, payload = request(
            "POST",
            f"/repos/{repo}/issues",
            auth,
            {"title": title, "body": body},
        )

        if status == 201 and isinstance(payload, dict):
            number = payload.get("number")
            url = payload.get("html_url")
            print(f"filed {path.name}: #{number} {url}")
            created.append({"file": path.name, "number": number, "url": url})
            seen.add(key)
            time.sleep(1)
        elif status in (403, 429):
            print(f"rate limited on {path.name}; sleeping 30s", file=sys.stderr)
            time.sleep(30)
        else:
            print(f"FAIL  {path.name}: {status} {payload}", file=sys.stderr)

    if created:
        ledger = ISSUE_DIR / ".filed.json"
        ledger.write_text(json.dumps(created, indent=2), encoding="utf-8")
        print(f"\nwrote {ledger.relative_to(ROOT)}")

    if DRY_RUN:
        print(f"\n{len(files)} issue(s) validated for {repo}")


if __name__ == "__main__":
    main()
