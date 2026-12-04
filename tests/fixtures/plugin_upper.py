#!/usr/bin/env python3
"""Minimal plugin used by the test suite."""

import json
import os
import sys

print("upper plugin starting", file=sys.stderr)
sys.stderr.flush()


def record_hook(method, params):
    path = os.environ.get("HOOK_LOG")
    if not path:
        return
    line = json.dumps({
        "method": method,
        "params": params,
        "secret": os.environ.get("VIBE_SECRET"),
    })
    with open(path, "a", encoding="utf-8") as handle:
        handle.write(line + "\n")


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
                "name": "upper",
                "version": "1.0.0",
                "tools": [{
                    "name": "upper",
                    "description": "Uppercase text.",
                    "parameters": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                        "required": ["text"],
                    },
                }],
                "hooks": ["on_tool_after"],
            },
        })
    elif method == "tools/call":
        arguments = request.get("params", {}).get("arguments", {})
        text = str(arguments.get("text", ""))
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "result": {"content": text.upper(), "isError": False},
        })
    elif method.startswith("hook."):
        record_hook(method, request.get("params", {}))
        continue
    else:
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "error": {"code": -32601, "message": "method not found"},
        })
