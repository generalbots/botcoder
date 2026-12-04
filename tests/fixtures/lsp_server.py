#!/usr/bin/env python3
"""Minimal LSP server used by the diagnostics test."""

import json
import sys


def read_message():
    length = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        text = line.decode(errors="replace").strip()
        if not text:
            break
        if text.lower().startswith("content-length:"):
            length = int(text.split(":", 1)[1].strip())
    if length is None:
        return None
    body = sys.stdin.buffer.read(length)
    return json.loads(body.decode())


def send(message):
    body = json.dumps(message)
    sys.stdout.write(f"Content-Length: {len(body)}\r\n\r\n{body}")
    sys.stdout.flush()


while True:
    message = read_message()
    if message is None:
        break
    method = message.get("method")
    identifier = message.get("id")

    if method == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": identifier,
            "result": {
                "capabilities": {"textDocumentSync": 1},
                "serverInfo": {"name": "fixture", "version": "1.0.0"},
            },
        })
    elif method == "initialized":
        continue
    elif method == "textDocument/didOpen":
        uri = message.get("params", {}).get("textDocument", {}).get("uri", "")
        send({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": [{
                    "range": {"start": {"line": 0, "character": 2}},
                    "severity": 1,
                    "message": "fixture error",
                }],
            },
        })
    elif method == "shutdown":
        send({"jsonrpc": "2.0", "id": identifier, "result": None})
    elif method == "exit":
        break
