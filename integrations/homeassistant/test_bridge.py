import unittest

from bridge import Bridge, describe, parse_include, service_call, translate, wanted


class Mapping(unittest.TestCase):
    def test_light_capabilities_and_state(self):
        attrs = {"friendly_name": "Desk", "supported_color_modes": ["color_temp", "hs"],
                 "min_color_temp_kelvin": 2202, "max_color_temp_kelvin": 6535}
        d = describe("light.desk", attrs)
        self.assertEqual(d["kind"], "light")
        self.assertEqual(d["capabilities"], {"brightness": True, "color_temp_k": [2202, 6535], "color": "hs"})
        v, a = translate("light.desk", "on", {"brightness": 128, "color_mode": "color_temp", "color_temp_kelvin": 2700})
        self.assertEqual((v, a), ("on", {"brightness": 128, "color_temp_k": 2700, "color_mode": "color_temp"}))
        v, a = translate("light.desk", "on", {"color_mode": "hs", "hs_color": [30.4, 80.6]})
        self.assertEqual(a["hs"], [30, 81])

    def test_unavailable_and_unknown(self):
        self.assertEqual(translate("light.x", "unavailable", {})[0], "unavailable")
        self.assertIsNone(translate("sensor.x", "unknown", {})[0])
        self.assertEqual(translate("sensor.x", "21.5", {})[0], 21.5)

    def test_states_fit_hydrogen(self):
        self.assertEqual(translate("media_player.tv", "standby", {})[0], "off")
        self.assertEqual(translate("lock.door", "opening", {})[0], "unlocking")
        self.assertEqual(translate("person.tj", "home", {})[0], "on")
        self.assertEqual(translate("person.tj", "not_home", {})[0], "off")
        v, a = translate("climate.bed", "heat", {"current_temperature": 19, "temperature": 21, "hvac_action": "heating"})
        self.assertEqual(a, {"current_temperature": 19, "temperature": 21, "hvac_action": "heating"})

    def test_filtering(self):
        self.assertTrue(wanted("light.a", {}, []))
        self.assertFalse(wanted("automation.a", {}, []))
        self.assertTrue(wanted("sensor.t", {"device_class": "temperature"}, []))
        self.assertFalse(wanted("sensor.rssi", {"device_class": "signal_strength"}, []))
        inc = parse_include("light., sensor.kitchen_, switch.kettle")
        self.assertTrue(wanted("light.a", {}, inc))
        self.assertTrue(wanted("sensor.kitchen_rssi", {}, inc))
        self.assertTrue(wanted("switch.kettle", {}, inc))
        self.assertFalse(wanted("switch.kettle2", {}, inc))

    def test_service_calls(self):
        self.assertEqual(service_call("light.a", "turn_on", {"brightness": 77, "color_temp_k": 3000}),
                         ("light", "turn_on", {"entity_id": "light.a", "brightness": 77, "color_temp_kelvin": 3000}))
        self.assertEqual(service_call("input_boolean.guest", "turn_off", {}),
                         ("input_boolean", "turn_off", {"entity_id": "input_boolean.guest"}))
        self.assertEqual(service_call("climate.c", "set_mode", {"mode": "heat"})[1:],
                         ("set_hvac_mode", {"entity_id": "climate.c", "hvac_mode": "heat"}))
        self.assertEqual(service_call("cover.c", "set_position", {"position": 40})[1], "set_cover_position")
        self.assertEqual(service_call("media_player.m", "set_volume", {"volume": 0.25})[2]["volume_level"], 0.25)
        with self.assertRaises(ValueError):
            service_call("sensor.s", "set_position", {})


class FakeHub:
    def __init__(self):
        self.announced, self.states = [], {}

    def announce(self, device, entities):
        self.announced.append((device, entities))

    def set_state(self, uid, value, attributes=None):
        self.states[uid] = (value, attributes)


class FakeHA:
    def __init__(self):
        self.calls = []
        self.data = [
            {"entity_id": "light.kitchen", "state": "on", "last_updated": "1",
             "attributes": {"friendly_name": "Kitchen", "supported_color_modes": ["brightness"], "brightness": 200}},
            {"entity_id": "sensor.kitchen_temp", "state": "21.3", "last_updated": "1",
             "attributes": {"friendly_name": "Kitchen temperature", "device_class": "temperature", "unit_of_measurement": "°C"}},
            {"entity_id": "automation.x", "state": "on", "last_updated": "1", "attributes": {}},
        ]

    def states(self):
        return self.data

    def registry(self):
        return [{"e": "light.kitchen", "area": "Kitchen", "d": "dev1", "dn": "Ceiling", "mf": "IKEA", "md": "TRADFRI"},
                {"e": "sensor.kitchen_temp", "area": "Kitchen", "d": None}]

    def call(self, domain, service, data):
        self.calls.append((domain, service, data))


class BridgeFlow(unittest.TestCase):
    def test_poll_announces_once_and_reports_changes(self):
        try:
            import hydrogen_sdk  # noqa: F401
        except ImportError:
            self.skipTest("hydrogen_sdk not installed")
        hub, ha = FakeHub(), FakeHA()
        b = Bridge(hub, ha, [])
        b.poll()
        self.assertEqual(len(hub.announced), 2)
        dev, ents = hub.announced[0]
        self.assertEqual((dev.name, dev.suggested_area, dev.manufacturer), ("Ceiling", "Kitchen", "IKEA"))
        self.assertEqual(hub.states["sensor.kitchen_temp"][0], 21.3)
        self.assertNotIn("automation.x", hub.states)
        b.poll()
        self.assertEqual(len(hub.announced), 2)
        ha.data[0] = {**ha.data[0], "state": "off", "last_updated": "2"}
        b.poll()
        self.assertEqual(hub.states["light.kitchen"][0], "off")


if __name__ == "__main__":
    unittest.main()
