#!/usr/bin/env python3
"""Generate the SDK operation map from the OpenAPI document.

Usage:
    python3 scripts/gen_sdk.py            # write sdk/generated/*
    python3 scripts/gen_sdk.py --check    # fail if committed output is stale
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_OPENAPI = ROOT / "openapi.json"
OUTPUT = ROOT / "sdk" / "generated"


def canonical(document: dict) -> bytes:
    return json.dumps(document, sort_keys=True, separators=(",", ":")).encode()


def operations(document: dict) -> list[dict]:
    items = []
    for path, entry in document.get("paths", {}).items():
        for method, operation in entry.items():
            items.append(
                {
                    "method": method.upper(),
                    "path": path,
                    "summary": operation.get("summary", ""),
                }
            )
    items.sort(key=lambda item: (item["path"], item["method"]))
    return items


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--openapi", default=str(DEFAULT_OPENAPI))
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()

    document = json.loads(Path(args.openapi).read_text(encoding="utf-8"))
    digest = hashlib.sha256(canonical(document)).hexdigest()
    payload = {
        "sha256": digest,
        "operations": operations(document),
    }

    OUTPUT.mkdir(parents=True, exist_ok=True)
    digest_path = OUTPUT / "openapi.sha256"
    operations_path = OUTPUT / "operations.json"

    if args.check:
        current = digest_path.read_text(encoding="utf-8").strip() if digest_path.exists() else ""
        if current != digest:
            print("sdk is stale: run python3 scripts/gen_sdk.py", file=sys.stderr)
            return 1
        print("sdk is up to date")
        return 0

    digest_path.write_text(digest + "\n", encoding="utf-8")
    operations_path.write_text(
        json.dumps(payload, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    print(f"wrote {digest_path.relative_to(ROOT)} and {operations_path.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
