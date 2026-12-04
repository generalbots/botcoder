"""Typed client for the General Bots Vibe CLI HTTP API."""

from __future__ import annotations

import json
import urllib.error
import urllib.parse
import urllib.request
from typing import Any, Dict, Iterable, Iterator, Optional


class VibeApiError(Exception):
    def __init__(self, status: int, code: str, message: str) -> None:
        super().__init__(message)
        self.status = status
        self.code = code


def parse_sse(lines: Iterable[str]) -> Iterator[Dict[str, Any]]:
    """Yield ``{"type", "data"}`` events from SSE lines."""
    event_type = "message"
    data_lines: list[str] = []

    for raw in lines:
        line = raw.rstrip("\r\n")
        if line == "":
            if data_lines:
                payload = "\n".join(data_lines)
                try:
                    data: Any = json.loads(payload)
                except json.JSONDecodeError:
                    data = payload
                yield {"type": event_type, "data": data}
            event_type = "message"
            data_lines = []
            continue
        if line.startswith(":"):
            continue
        if line.startswith("event:"):
            event_type = line[6:].strip()
        elif line.startswith("data:"):
            data_lines.append(line[5:].strip())


class VibeClient:
    def __init__(self, base_url: str, token: str, timeout: float = 30.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.token = token
        self.timeout = timeout

    def _request(self, method: str, path: str, body: Optional[dict] = None) -> Any:
        data = json.dumps(body).encode() if body is not None else None
        request = urllib.request.Request(self.base_url + path, data=data, method=method)
        request.add_header("authorization", f"Bearer {self.token}")
        request.add_header("content-type", "application/json")
        try:
            with urllib.request.urlopen(request, timeout=self.timeout) as response:
                payload = response.read().decode()
                return json.loads(payload) if payload else {}
        except urllib.error.HTTPError as error:
            payload = error.read().decode(errors="replace")
            code = "http_error"
            message = payload
            try:
                parsed = json.loads(payload)
                code = parsed.get("error", {}).get("code", code)
                message = parsed.get("error", {}).get("message", message)
            except json.JSONDecodeError:
                pass
            raise VibeApiError(error.code, code, message) from error

    def list_sessions(self) -> Any:
        return self._request("GET", "/api/sessions")

    def create_session(self, **options: Any) -> Any:
        return self._request("POST", "/api/sessions", options)

    def get_session(self, session_id: str) -> Any:
        return self._request("GET", f"/api/sessions/{session_id}")

    def delete_session(self, session_id: str) -> Any:
        return self._request("DELETE", f"/api/sessions/{session_id}")

    def send_message(self, session_id: str, content: str) -> Any:
        return self._request(
            "POST", f"/api/sessions/{session_id}/messages", {"content": content}
        )

    def models(self) -> Any:
        return self._request("GET", "/api/models")

    def tools(self) -> Any:
        return self._request("GET", "/api/tools")

    def stream(self, session_id: str, prompt: str) -> Iterator[Dict[str, Any]]:
        query = urllib.parse.urlencode({"prompt": prompt})
        path = f"/api/sessions/{session_id}/stream?{query}"
        request = urllib.request.Request(self.base_url + path, method="GET")
        request.add_header("authorization", f"Bearer {self.token}")
        with urllib.request.urlopen(request, timeout=self.timeout) as response:
            yield from parse_sse(line.decode() for line in response)
