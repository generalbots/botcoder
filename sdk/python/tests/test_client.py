import unittest

from vibe.client import parse_sse


class ParseSseTests(unittest.TestCase):
    def test_single_event(self):
        events = list(parse_sse(["event: delta", 'data: {"text":"hi"}', ""]))
        self.assertEqual(events, [{"type": "delta", "data": {"text": "hi"}}])

    def test_multiple_events(self):
        lines = [
            "event: delta",
            'data: {"text":"a"}',
            "",
            "event: done",
            "data: {}",
            "",
        ]
        events = list(parse_sse(lines))
        self.assertEqual([event["type"] for event in events], ["delta", "done"])

    def test_multiline_data(self):
        events = list(parse_sse(["data: a", "data: b", ""]))
        self.assertEqual(events[0]["data"], "a\nb")

    def test_ignores_comments(self):
        events = list(parse_sse([": keep-alive", "", "event: x", "data: 1", ""]))
        self.assertEqual(events[0]["type"], "x")


if __name__ == "__main__":
    unittest.main()
