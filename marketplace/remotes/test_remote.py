import json
import os
import unittest
from unittest.mock import patch, Mock

from remote import PS4, Samsung, WiiU


class Remotes(unittest.TestCase):
    @patch("remote.request")
    def test_wii(self, request):
        request.side_effect = ["Mario", '{"123":"Mario"}', "", ""]
        wii = WiiU("192.168.1.2")
        self.assertEqual(wii.poll(), ("on", "Mario"))
        wii.send("select_source", {"source": "Mario"})
        request.assert_called_with(wii.host, 8572, "launch/title", "POST", {"title": "123"})
        wii.send("turn_off", {})
        request.assert_called_with(wii.host, 8572, "power/shutdown", "POST", None)
        with self.assertRaises(ValueError):
            wii.send("turn_on", {})

    @patch.dict(os.environ, {"PS_CREDENTIAL": "test", "PS_PIN": ""})
    @patch("pyps4_2ndscreen.ps4.Ps4Legacy")
    def test_ps4(self, legacy):
        ps = PS4("192.168.1.2")
        pad = legacy.return_value
        pad.is_standby = True
        self.assertEqual(ps.poll()[0], "off")
        ps.send("turn_on", {})
        pad.wakeup.assert_called_once()
        pad.is_standby = False
        pad.running_app_name = "Game"
        pad.running_app_titleid = "CUSA00001"
        self.assertEqual(ps.poll(), ("on","Game"))
        ps.send("select_source", {"source":"Enter"})
        pad.remote_control.assert_called_once_with("enter")
        ps.send("turn_off", {})
        pad.standby.assert_called_once()

    @patch("remote.request")
    def test_samsung(self, request):
        tv = Samsung("192.168.1.2")
        request.return_value = json.dumps({"device":{"name":"Living room", "PowerState":"on"}})
        self.assertEqual(tv.poll(), ("on", "Living room"))
        tv.key = Mock()
        tv.send("select_source", {"source":"Volume +"})
        tv.key.assert_called_once_with("VOLUP")
        with self.assertRaises(ValueError):
            tv.send("select_source", {"source":"KEY_FACTORY"})
        request.side_effect = TimeoutError()
        tv.send("turn_off", {})
        tv.key.assert_called_once()

    @patch("remote.socket.socket")
    @patch.dict(os.environ, {"TV_MAC": "00:11:22:33:44:55"})
    def test_wake_packet(self, sock):
        Samsung("192.168.1.2").send("turn_on", {})
        sock.return_value.__enter__.return_value.sendto.assert_called_once_with(
            bytes.fromhex("ff"*6+"001122334455"*16), ("255.255.255.255",9))


if __name__ == "__main__":
    unittest.main()
