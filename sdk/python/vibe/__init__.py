"""General Bots Vibe CLI client package."""

from .client import VibeApiError, VibeClient, parse_sse

__all__ = ["VibeApiError", "VibeClient", "parse_sse"]
