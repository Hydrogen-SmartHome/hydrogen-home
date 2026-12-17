import unittest
from types import SimpleNamespace
from unittest.mock import AsyncMock, Mock

from fryer import Fryer


def fixture():
    first = SimpleNamespace(cook_status="cooking", total_time_remaining=321,
                            cook_set_temp=180, temp_unit="c", connection_status="online")
    second = SimpleNamespace(cook_status="pullOut", total_time_remaining=120,
                             cook_set_temp=392, temp_unit="f")
    return SimpleNamespace(cid="test", device_type="CAF-TF102S", device_name="TwinFry",
                           is_dual_chamber=True, state=first, state_chamber_1=first,
                           state_chamber_2=second, work_chamber=1,
                           update=AsyncMock(), end=AsyncMock(return_value=True))


class BasketTests(unittest.IsolatedAsyncioTestCase):
    async def test_dual(self):
        hub, device = Mock(), fixture()
        f = Fryer(hub, device)
        await f.poll()
        hub.set_state.assert_any_call(f.key(2, "drawer"), "on")
        hub.set_state.assert_any_call(f.key(2, "target"), 200)
        hub.set_state.assert_any_call(f.key(1, "remaining"), 321)
        device.state.cook_status = "cookEnd"
        await f.poll()
        await f.poll()
        hub.event.assert_called_once_with(f.key(1, "status"), "cooking_finished", {"basket": "Basket 1"})

    async def test_stop_guard(self):
        device = fixture()
        f = Fryer(Mock(), device)
        device.work_chamber = 3
        with self.assertRaises(ValueError):
            await f.end(1, False)
        with self.assertRaises(ValueError):
            await f.end(2, True)
        device.end.assert_not_called()
        await f.end(1, True)
        device.end.assert_awaited_once_with(chamber=1)

    async def test_single_and_offline(self):
        hub, device = Mock(), fixture()
        device.is_dual_chamber = False
        device.state.cook_status = "cookEnd"
        f = Fryer(hub, device)
        await f.poll()
        hub.event.assert_not_called()
        self.assertEqual(len(hub.announce.call_args.args[1]), 4)
        device.state.connection_status = "offline"
        await f.poll()
        hub.set_state.assert_any_call(f.key(1, "status"), "unavailable")


if __name__ == "__main__":
    unittest.main()
