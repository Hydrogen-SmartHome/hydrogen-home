# hydrogen-sdk (Python)

Write Hydrogen integrations in Python. The SDK needs only `paho-mqtt`; it never runs inside the core.

```sh
pip install ./sdk/python
H2_MQTT_PASSWORD=$(jq -r .hydrogen data/mqtt_users.json) python sdk/python/examples/fake_plug.py
```

See the module docstring in `hydrogen_sdk/__init__.py` and [`docs/protocol.md`](../../docs/protocol.md).
