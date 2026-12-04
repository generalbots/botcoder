#!/usr/bin/env python3
"""Minimal browser driver used by the test suite."""

import json
import os
import sys


def reply(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()


for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        request = json.loads(line)
    except json.JSONDecodeError:
        continue

    identifier = request.get("id")
    action = request.get("action")

    if action == "open":
        reply({"id": identifier, "ok": True, "result": {"title": "fixture"}})
    elif action == "text":
        reply({"id": identifier, "ok": True, "result": "page text"})
    elif action == "screenshot":
        path = request.get("path", "")
        try:
            open(path, "wb").close()
            reply({"id": identifier, "ok": True, "result": path})
        except OSError as error:
            reply({"id": identifier, "ok": False, "error": str(error)})
    elif action == "close":
        reply({"id": identifier, "ok": True, "result": "closed"})
        break
    else:
        reply({"id": identifier, "ok": True, "result": action})
