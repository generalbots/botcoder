#!/usr/bin/env python3
"""Minimal MCP stdio server used by the test suite."""

import json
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

    method = request.get("method")
    identifier = request.get("id")

    if method == "initialize":
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "echo", "version": "1.0.0"},
            },
        })
    elif method == "notifications/initialized":
        continue
    elif method == "tools/list":
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "result": {
                "tools": [{
                    "name": "echo",
                    "description": "Echo the arguments back.",
                    "inputSchema": {
                        "type": "object",
                        "properties": {"text": {"type": "string"}},
                        "required": ["text"],
                    },
                }]
            },
        })
    elif method == "tools/call":
        arguments = request.get("params", {}).get("arguments", {})
        text = arguments.get("text", "")
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "result": {
                "content": [{"type": "text", "text": "echo: " + str(text)}],
                "isError": False,
            },
        })
    elif method == "shutdown":
        reply({"jsonrpc": "2.0", "id": identifier, "result": {}})
        break
    else:
        reply({
            "jsonrpc": "2.0",
            "id": identifier,
            "error": {"code": -32601, "message": "method not found"},
        })
