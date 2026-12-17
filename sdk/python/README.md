# Hydrogen SDK for Python

[Example](examples/fake_plug.py) &nbsp; | &nbsp; [SDK source](hydrogen_sdk/__init__.py) &nbsp; | &nbsp; [MQTT protocol](../../docs/protocol.md)

## Run the virtual plug

Write Hydrogen integrations in Python. The SDK needs only `paho-mqtt`; it never runs inside the core.

```sh
pip install ./sdk/python
H2_MQTT_PASSWORD=$(jq -r .hydrogen data/mqtt_users.json) python sdk/python/examples/fake_plug.py
```

Open **Office** and toggle **Python Plug**. The example reports switch state and simulated power readings.

See the module docstring in `hydrogen_sdk/__init__.py` and [`docs/protocol.md`](../../docs/protocol.md).
