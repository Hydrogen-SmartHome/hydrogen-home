"""Run: python -m unittest discover integrations/zigbee/tests"""
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import mapping as m  # noqa: E402


def ep(i, clusters, device_type=0, **facts):
    return m.EndpointInfo(i, device_type, clusters, facts)


class Entities(unittest.TestCase):
    def test_color_bulb(self):
        info = m.DeviceInfo("00:17:88:01:0b:2c:3d:4e", "Philips", "LCA001", [ep(11, [0, 3, 4, 5, 6, 8, 0x300], 0x010D, color_capabilities=0x1F, min_mireds=153, max_mireds=500)])
        [light] = m.entities_for(info)
        self.assertEqual((light.key, light.kind, light.name), ("11-light", "light", "Philips LCA001"))
        self.assertEqual(light.capabilities, {"brightness": True, "color_temp_k": [2000, 6540], "color": "hs"})
        self.assertEqual(m.device_uid(info.ieee), "zb-001788010b2c3d4e")

    def test_plug_with_metering(self):
        info = m.DeviceInfo("a", "IKEA of Sweden", "TRADFRI control outlet", [ep(1, [6, 0x702, 0xB04], 0x010A)])
        kinds = [(p.key, p.kind, p.device_class) for p in m.entities_for(info)]
        self.assertEqual(kinds, [("1-switch", "switch", "outlet"), ("1-energy", "sensor", "energy"), ("1-power", "sensor", "power")])

    def test_battery_sensor(self):
        info = m.DeviceInfo("b", "LUMI", "lumi.weather", [ep(1, [0, 1, 0x402, 0x405, 0x403])], power_source_mains=False)
        self.assertEqual([p.key for p in m.entities_for(info)], ["1-temperature", "1-humidity", "1-pressure", "1-battery"])

    def test_ias_door(self):
        info = m.DeviceInfo("c", "Sonoff", "DS01", [ep(1, [0, 1, 0x500], zone_type=0x0015)], power_source_mains=False)
        ias = m.entities_for(info)[0]
        self.assertEqual((ias.kind, ias.device_class, ias.name), ("binary_sensor", "door", "Sonoff DS01 Door"))

    def test_two_gang_switch_names(self):
        info = m.DeviceInfo("d", "Acme", "2G", [ep(1, [6]), ep(2, [6])])
        self.assertEqual([p.name for p in m.entities_for(info)], ["Acme 2G 1", "Acme 2G 2"])


class Updates(unittest.TestCase):
    def plan(self, key, kind="sensor"):
        return m.EntityPlan(key, int(key.split("-")[0]), kind, "x")

    def test_light(self):
        p, cache = self.plan("1-light", "light"), {}
        self.assertEqual(m.update(p, 6, 0, True, {}, cache), ("on", {}))
        self.assertEqual(m.update(p, 8, 0, 254, {}, cache), (None, {"brightness": 255}))
        self.assertEqual(m.update(p, 0x300, 7, 370, {}, cache), (None, {"color_temp_k": 2700, "color_mode": "color_temp"}))
        self.assertEqual(m.update(p, 0x300, 0, 127, {}, cache), (None, {}))
        self.assertEqual(m.update(p, 0x300, 1, 254, {}, cache), (None, {"hs": [180.0, 100.0]}))
        self.assertIsNone(m.update(p, 0x402, 0, 2000, {}, cache))

    def test_sensors(self):
        self.assertEqual(m.update(self.plan("1-temperature"), 0x402, 0, 2154, {}, {}), (21.5, {}))
        self.assertIsNone(m.update(self.plan("1-temperature"), 0x402, 0, -0x8000, {}, {}))
        self.assertEqual(m.update(self.plan("1-humidity"), 0x405, 0, 4567, {}, {}), (45.7, {}))
        self.assertEqual(m.update(self.plan("1-illuminance"), 0x400, 0, 30001, {}, {}), (1000, {}))
        self.assertEqual(m.update(self.plan("1-battery"), 1, 0x21, 200, {}, {}), (100, {}))
        self.assertEqual(m.update(self.plan("1-ias", "binary_sensor"), 0x500, 2, 0b101, {}, {}), ("on", {}))
        self.assertEqual(m.update(self.plan("1-occupancy", "binary_sensor"), 0x406, 0, 0, {}, {}), ("off", {}))
        self.assertEqual(m.update(self.plan("1-energy"), 0x702, 0, 123456, {"meter_divisor": 1000}, {}), (123.456, {}))
        self.assertEqual(m.update(self.plan("1-power"), 0xB04, 0x50B, 1234, {"power_divisor": 10}, {}), (123.4, {}))


class Commands(unittest.TestCase):
    light = m.EntityPlan("1-light", 1, "light", "x", capabilities={"brightness": True, "color_temp_k": [2000, 6500], "color": "hs"})

    def test_turn_on_with_everything(self):
        calls = m.plan_command(self.light, "turn_on", {"brightness": 128, "color_temp_k": 2700, "transition": 1.5})
        self.assertEqual([(c.cluster, c.command, c.args) for c in calls], [
            (8, "move_to_level_with_on_off", {"level": 127, "transition_time": 15}),
            (0x300, "move_to_color_temp", {"color_temp_mireds": 370, "transition_time": 15}),
        ])
        hs = m.plan_command(self.light, "turn_on", {"hs": [90, 50]})
        self.assertEqual([c.command for c in hs], ["on", "move_to_hue_and_saturation"])
        self.assertEqual(hs[1].args, {"hue": 64, "saturation": 127, "transition_time": 0})

    def test_off_and_switch(self):
        self.assertEqual([c.command for c in m.plan_command(self.light, "turn_off", {})], ["off"])
        self.assertEqual(m.plan_command(self.light, "turn_off", {"transition": 2})[0].args, {"level": 0, "transition_time": 20})
        sw = m.EntityPlan("1-switch", 1, "switch", "x")
        self.assertEqual(m.plan_command(sw, "turn_on", {})[0].command, "on")
        with self.assertRaises(ValueError):
            m.plan_command(sw, "set_temperature", {})
        with self.assertRaises(ValueError):
            m.plan_command(m.EntityPlan("1-temperature", 1, "sensor", "x"), "turn_on", {})


if __name__ == "__main__":
    unittest.main()
