# Bambu Lab LAN monitoring

Run one Python process per printer alongside Hydrogen. The printer must
allow local MQTT access on TCP port 8883. Check its network settings for
the IP address and LAN access code, and its device information for the
serial number. Use the exact serial number including case.

The first connection trusts the certificate presented by the printer.
Verify the IP address and use a trusted network for setup. The bridge
stores the certificate fingerprint in
`~/.config/hydrogen/bambulab/<serial>.sha256`. If it changes, the bridge
refuses to send the access code. Verify the printer and certificate change
before moving the old fingerprint file aside and restarting the bridge.

From the repository root, install the Python runtime dependencies once with
`python3 -m venv .venv` and `.venv/bin/pip install ./sdk/python`. Start Hydrogen
from the repository root. Hydrogen supplies the MQTT connection automatically.

Open **Settings → Add-ons → Bambu Lab → Set up**. Enter the printer IP address,
serial number, LAN access code and optional display name. Select **Save and enable**.
The Settings form manages one printer.

Find the printer under devices without a room. It reports print state,
progress, minutes remaining, current and total layers, and nozzle, bed and
chamber temperatures. Unsupported readings stay unavailable. Values reflect
the printer's last report, so an idle printer may retain the last job's
progress. The bridge requests a snapshot on connection and listens for
updates. It sends no print or motion commands.

Run tests with `.venv/bin/python -m unittest discover -s integrations/bambulab`.
