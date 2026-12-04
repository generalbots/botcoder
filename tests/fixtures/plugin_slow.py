#!/usr/bin/env python3
"""Plugin that never answers a tool call, used for timeout tests."""

import json
import sys
import time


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
    method = request.get("method")
    identifier = request.get("id")
    if method == "plugin.manifest":
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "result": {
                "name": "slow",
                "version": "1.0.0",
                "tools": [{
                    "name": "slow",
                    "description": "Never answers.",
                    "parameters": {"type": "object"},
                }],
                "hooks": [],
            },
        })
    elif method == "tools/call":
        time.sleep(30)
    elif method.startswith("hook."):
        continue
    else:
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "error": {"code": -32601, "message": "method not found"},
        })
