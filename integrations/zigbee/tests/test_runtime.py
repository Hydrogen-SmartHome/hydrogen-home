"""The bridge against real zigpy objects, with the radio replaced by a recorder.

Needs zigpy (skipped otherwise). Run: python -m unittest discover integrations/zigbee/tests
"""
import asyncio
import os
import sys
import unittest
import unittest.mock

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "..", "..", "sdk", "python"))

try:
    import zigpy.application
    import zigpy.device
    import zigpy.types as t
    import zigpy.zcl.foundation as foundation
except ImportError:  # pragma: no cover
    zigpy = None


class FakeH2:
    def __init__(self):
        self.announced, self.states, self.removed = {}, {}, []

    def announce(self, device, entities):
        self.announced[device.unique_id] = (device, entities)

    def set_state(self, uid, value, attributes=None):
        prev = self.states.get(uid, (None, {}))
        self.states[uid] = (value, {**prev[1], **(attributes or {})})

    def remove_device(self, uid):
        self.removed.append(uid)


if zigpy:
    class FakeApp(zigpy.application.ControllerApplication):
        async def connect(self): pass
        async def disconnect(self): pass
        async def start_network(self): pass
        async def force_remove(self, dev): pass
        async def load_network_info(self, *, load_devices=False): pass
        async def write_network_info(self, *, network_info, node_info): pass
        async def reset_network_info(self): pass
        async def permit_ncp(self, time_s=60): self.permitted = time_s
        async def permit_with_link_key(self, node, link_key, time_s=60): pass
        async def add_endpoint(self, descriptor): pass
        async def send_packet(self, packet): pass


@unittest.skipIf(zigpy is None, "zigpy is not installed")
class Runtime(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        import zigbee

        self.zigbee = zigbee
        self.app = FakeApp({"device": {"path": "/dev/null"}, "database_path": None})
        self.app.state.node_info.ieee = t.EUI64.convert("00:00:00:00:00:00:00:01")
        self.app.state.node_info.nwk = 0
        self.sent = []

        async def request(dev, profile, cluster, src_ep, dst_ep, sequence, data, **kw):
            self.sent.append((cluster, data))
            return foundation.GENERAL_COMMANDS[foundation.GeneralCommand.Default_Response].schema(command_id=data[2], status=foundation.Status.SUCCESS)

        self.patch = unittest.mock.patch.object(zigpy.device.Device, "request", request)
        self.patch.start()
        self.h2 = FakeH2()
        self.bridge = zigbee.Bridge(self.h2, self.app, asyncio.get_running_loop(), "znp")
        memory = {(6, 0): 1, (8, 0): 127, (0x300, 0x400A): 0x10, (0x300, 0x400B): 153, (0x300, 0x400C): 454, (0x300, 7): 370}

        async def read(cluster, attrs):
            return {a: memory[(cluster.cluster_id, a)] for a in attrs if (cluster.cluster_id, a) in memory}

        self.bridge.read = read

    async def asyncTearDown(self):
        self.patch.stop()

    def bulb(self):
        dev = self.app.add_device(t.EUI64.convert("00:17:88:01:0b:2c:3d:4e"), 0x1234)
        dev.node_desc = None
        ep = dev.add_endpoint(11)
        ep.profile_id, ep.device_type = 260, 0x010C
        for c in (0, 6, 8, 0x300):
            ep.add_input_cluster(c)
        dev.manufacturer, dev.model = "Philips", "LTA009"
        return dev, ep

    async def test_setup_state_commands(self):
        dev, ep = self.bulb()
        await self.bridge.setup(dev)
        uid = "zb-001788010b2c3d4e"
        device, entities = self.h2.announced[uid]
        self.assertEqual(device.name, "Philips LTA009")
        self.assertEqual([(e.unique_id, e.kind, e.capabilities) for e in entities], [(uid + "-11-light", "light", {"brightness": True, "color_temp_k": [2200, 6540]})])
        state, attrs = self.h2.states[uid + "-11-light"]
        self.assertEqual((state, attrs["brightness"], attrs["color_temp_k"]), ("on", 128, 2700))

        # A report from the device.
        ep.in_clusters[6].update_attribute(0, 0)
        self.assertEqual(self.h2.states[uid + "-11-light"][0], "off")

        # A command goes out as ZCL frames on the right clusters.
        self.sent.clear()
        await self.bridge.command(uid + "-11-light", "turn_on", {"brightness": 255, "color_temp_k": 4000})
        clusters = [c for c, _ in self.sent]
        self.assertEqual(clusters, [8, 0x300])
        self.assertEqual(self.sent[0][1][2], 0x04)  # move_to_level_with_on_off
        self.assertEqual(self.sent[0][1][3], 254)  # level
        self.assertEqual(self.sent[1][1][2], 0x0A)  # move_to_color_temp
        with self.assertRaises(ValueError):
            await self.bridge.command("zb-nope-1-light", "turn_on", {})

    async def test_actions_and_removal(self):
        r = await self.bridge.action("permit_join", {"seconds": 999})
        self.assertEqual(r["open_for"], 254)
        status = await self.bridge.action("status", {})
        self.assertEqual(status["radio"], "znp")
        self.assertIsNotNone(status["permit_until"])
        dev, _ = self.bulb()
        self.bridge.device_joined(dev)
        self.assertEqual((await self.bridge.action("status", {}))["joining"][0]["stage"], "joined")
        await self.bridge.setup(dev)
        self.assertEqual((await self.bridge.action("status", {}))["joining"], [])
        self.bridge.device_removed(dev)
        self.assertEqual(self.h2.removed, ["zb-001788010b2c3d4e"])
        self.assertEqual(self.bridge.entities, {})
        with self.assertRaises(ValueError):
            await self.bridge.action("explode", {})


if __name__ == "__main__":
    unittest.main()
