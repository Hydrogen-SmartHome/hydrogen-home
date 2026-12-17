"""Run: python -m unittest discover sdk/python/tests"""
import concurrent.futures
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from hydrogen_sdk import Action, Integration  # noqa: E402


class Msg:
    def __init__(self, topic, payload):
        self.topic, self.payload = topic, json.dumps(payload).encode()


class ActionTests(unittest.TestCase):
    def setUp(self):
        self.h2 = Integration("t")
        self.sent = []
        self.h2._publish = lambda suffix, payload, retain=True: self.sent.append((suffix, payload))

    def test_results_errors_and_futures(self):
        later = concurrent.futures.Future()

        @self.h2.on_action
        def act(a):
            self.assertIsInstance(a, Action)
            if a.action == "sync":
                return {"n": a.data["n"]}
            if a.action == "later":
                return later
            raise ValueError("nope")

        self.h2._on_message(None, None, Msg("h2/t/action", {"id": 1, "action": "sync", "data": {"n": 2}}))
        self.h2._on_message(None, None, Msg("h2/t/action", {"id": 2, "action": "bad"}))
        self.h2._on_message(None, None, Msg("h2/t/action", {"id": 3, "action": "later"}))
        self.assertEqual(len(self.sent), 2)
        later.set_result({"code": "x"})
        self.assertEqual(self.sent, [
            ("result", {"id": 1, "ok": True, "data": {"n": 2}}),
            ("result", {"id": 2, "ok": False, "error": "nope"}),
            ("result", {"id": 3, "ok": True, "data": {"code": "x"}}),
        ])

    def test_commands_still_work(self):
        self.h2.on_command(lambda c: None)
        self.h2._on_message(None, None, Msg("h2/t/command/a", {"id": 4, "entity_id": "s.a", "unique_id": "a", "service": "turn_on"}))
        self.assertEqual(self.sent, [("result", {"id": 4, "ok": True})])


if __name__ == "__main__":
    unittest.main()
