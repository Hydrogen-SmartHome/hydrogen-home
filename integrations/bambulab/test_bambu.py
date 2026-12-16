import json
import unittest
from unittest.mock import Mock, call

from bambu import Printer, FIELDS


class PrinterTests(unittest.TestCase):
    def setUp(self):
        self.hub = Mock()
        self.printer = Printer(self.hub, "ABC", "Studio")
        self.hub.set_state.reset_mock()

    def send(self, payload):
        self.printer.message(None, None, Mock(payload=payload))

    def test_partial_reports_and_disconnect(self):
        self.send(b'{"print":{"gcode_state":"RUNNING","mc_percent":"35"}}')
        self.send(b'{"print":{"nozzle_temper":202.13,"mc_percent":35}}')
        self.assertEqual(self.hub.set_state.call_count, 3)
        self.hub.set_state.assert_has_calls([
            call("gcode_state", "RUNNING"), call("mc_percent", 35),
            call("nozzle_temper", 202.1)], any_order=True)
        self.printer.offline()
        self.assertEqual(self.printer.values, dict.fromkeys(FIELDS, "unavailable"))
        self.send(b'{"print":{"mc_percent":35}}')
        self.hub.set_state.assert_called_with("mc_percent", 35)

    def test_invalid_reports(self):
        for payload in [b'bad', b'[]', b'{"print":null}', b'{"info":{}}',
                        b'{"print":{"mc_percent":101,"bed_temper":"NaN","layer_num":false}}']:
            self.send(payload)
        self.hub.set_state.assert_not_called()

    def test_snapshot(self):
        client = Mock()
        self.printer.connected(client, None, None, Mock(is_failure=False), None)
        client.subscribe.assert_called_once_with("device/ABC/report")
        topic, body = client.publish.call_args.args
        self.assertEqual(topic, "device/ABC/request")
        self.assertEqual(json.loads(body)["pushing"]["command"], "pushall")
