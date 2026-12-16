"""Read Bambu Lab LAN telemetry and publish it to Hydrogen."""
import hashlib
import json
import logging
import math
import os
from pathlib import Path
import re
import ssl

import paho.mqtt.client as mqtt
from hydrogen_sdk import Device, Entity, Integration


# Printer temperatures must not contribute to ambient room summaries.
FIELDS = {
    "gcode_state": ("Print status", None),
    "mc_percent": ("Print progress", "%"),
    "mc_remaining_time": ("Time remaining", "min"),
    "layer_num": ("Current layer", None),
    "total_layer_num": ("Total layers", None),
    "nozzle_temper": ("Nozzle temperature", "°C"),
    "bed_temper": ("Bed temperature", "°C"),
    "chamber_temper": ("Chamber temperature", "°C"),
}


def printer_tls(pin):
    # LAN firmware uses private certificates. Pin before MQTT sends credentials.
    class PrinterSocket(ssl.SSLSocket):
        def do_handshake(self, *args, **kwargs):
            super().do_handshake(*args, **kwargs)
            digest = hashlib.sha256(self.getpeercert(binary_form=True)).hexdigest()
            try:
                with pin.open("x") as file:
                    file.write(digest)
                logging.info("Saved printer certificate fingerprint in %s", pin)
            except FileExistsError:
                if pin.read_text().strip() != digest:
                    logging.error("Printer certificate changed. Verify the printer before replacing %s", pin)
                    self.close()
                    raise ssl.SSLError("Printer fingerprint mismatch")

    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.check_hostname = False
    context.verify_mode = ssl.CERT_NONE
    context.sslsocket_class = PrinterSocket
    return context


class Printer:
    def __init__(self, hub, serial, name):
        self.hub = hub
        self.topic = f"device/{serial}"
        self.values = {}
        hub.announce(Device("printer", name, manufacturer="Bambu Lab"), [
            Entity(key, "sensor", f"{name} · {label}", unit=unit)
            for key, (label, unit) in FIELDS.items()
        ])
        self.offline()

    def update(self, key, value):
        if self.values.get(key) != value:
            self.values[key] = value
            self.hub.set_state(key, value)

    def offline(self):
        for key in FIELDS:
            self.update(key, "unavailable")

    def connected(self, client, userdata, flags, reason, properties):
        if reason.is_failure:
            logging.warning("Printer connection refused: %s", reason)
            return
        client.subscribe(self.topic + "/report")
        client.publish(self.topic + "/request", json.dumps({
            "pushing": {"sequence_id": "0", "command": "pushall"}
        }))

    def message(self, client, userdata, msg):
        try:
            payload = json.loads(msg.payload)
        except ValueError:
            return
        report = payload.get("print") if isinstance(payload, dict) else None
        if not isinstance(report, dict):
            return
        # Some printers send only changed fields after the initial snapshot.
        for key in FIELDS.keys() & report.keys():
            value = report[key]
            if key == "gcode_state":
                if isinstance(value, str) and value:
                    self.update(key, value)
                continue
            if isinstance(value, bool):
                continue
            try:
                value = float(value)
            except (TypeError, ValueError, OverflowError):
                continue
            if not math.isfinite(value) or value < 0 or (key == "mc_percent" and value > 100):
                continue
            self.update(key, round(value, 1) if key.endswith("_temper") else int(value))


def main():
    logging.basicConfig(level=logging.INFO)
    serial = os.environ["BAMBU_SERIAL"].strip()
    if not re.fullmatch("[a-zA-Z0-9]{1,48}", serial):
        raise SystemExit("Invalid BAMBU_SERIAL")
    pins = Path.home() / ".config" / "hydrogen" / "bambulab"
    pins.mkdir(mode=0o700, parents=True, exist_ok=True)
    hub = Integration.from_env("bambulab-" + serial.lower())
    printer = Printer(hub, serial, os.getenv("BAMBU_NAME", "Bambu Lab"))
    client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2)
    client.username_pw_set("bblp", os.environ["BAMBU_ACCESS_CODE"])
    client.tls_set_context(printer_tls(pins / (serial + ".sha256")))
    client.on_connect = printer.connected
    client.on_message = printer.message
    client.on_disconnect = lambda *_: printer.offline()
    client.reconnect_delay_set(2, 60)
    client.connect_async(os.environ["BAMBU_HOST"], 8883, keepalive=30)
    hub.connect()
    try:
        client.loop_forever(retry_first_connection=True)
    except KeyboardInterrupt:
        pass
    finally:
        client.disconnect()
        hub.shutdown()


if __name__ == "__main__":
    main()
