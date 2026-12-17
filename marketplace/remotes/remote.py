"""One local media player per installed Hydrogen remote."""
import base64
import hashlib
import http.client
import json
import os
import re
import socket
import ssl
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from ipaddress import IPv4Address
from pathlib import Path
from urllib.parse import urlencode

from hydrogen_sdk import Device, Entity, Integration


def request(host, port, path, method="GET", body=None):
    conn = http.client.HTTPConnection(host, port, timeout=3)
    try:
        conn.request(method, "/" + path, json.dumps(body) if body else None,
                     {"Content-Type": "application/json"})
        response = conn.getresponse()
        if not 200 <= response.status < 300:
            raise ValueError(f"Device returned HTTP {response.status}")
        return response.read(1048576).decode().strip()
    finally:
        conn.close()


class Remote:
    def __init__(self, host):
        self.host = host
        self.actions = {}

    def send(self, service, data):
        if service == "select_source":
            action = self.actions.get(data.get("source"))
            if action:
                return action()
        raise ValueError("Unsupported remote action")


class WiiU(Remote):
    name, brand = "Wii U", "Nintendo"

    def __init__(self, host):
        super().__init__(host)
        self.port = int(os.getenv("WII_PORT", "8572"))
        self.actions = {"Wii U Menu": lambda: self.api("launch/menu", "POST")}
        self.refresh = 0

    def api(self, path, method="GET", body=None):
        return request(self.host, self.port, path, method, body)

    def poll(self):
        title = self.api("title/current")
        if time.monotonic() >= self.refresh:
            self.refresh = time.monotonic() + 120
            games = json.loads(self.api("title/list"))
            self.actions = {"Wii U Menu": self.actions["Wii U Menu"]}
            for key, name in games.items():
                if key.isdecimal() and name:
                    self.actions[name] = lambda k=key: self.api("launch/title", "POST", {"title": k})
        return "on", title

    def send(self, service, data):
        if service == "turn_off":
            return self.api("power/shutdown", "POST")
        return super().send(service, data)


class PS4(Remote):
    name, brand = "PlayStation 4", "Sony"

    def __init__(self, host):
        super().__init__(host)
        from pyps4_2ndscreen.ps4 import Ps4Legacy
        self.console = Ps4Legacy(host, os.getenv("PS_CREDENTIAL", ""), "Hydrogen")
        self.pin = os.getenv("PS_PIN")
        if self.console.credential:
            for key in ("Up", "Down", "Left", "Right", "Enter", "Back", "Option", "PS"):
                self.actions[key] = lambda k=key: self.console.remote_control(k.lower())

    def poll(self):
        ps = self.console
        if not ps.get_status():
            return "unavailable", None
        if ps.is_standby:
            return "off", "Rest Mode"
        if self.pin and ps.credential:
            pin, self.pin = self.pin, None
            marker = Path(".paired-" + hashlib.sha256((self.host+ps.credential).encode()).hexdigest())
            if not marker.exists():
                try:
                    ps.login(pin)
                    marker.touch()
                except Exception:
                    self.failed = True
                    return "on", "Pairing failed. Check the PIN and save again."
                finally:
                    if ps.connected:
                        ps.close()
        if getattr(self, "failed", False):
            return "on", "Pairing failed. Check the PIN and save again."
        title, code = ps.running_app_name, ps.running_app_titleid
        if title and code and ps.credential:
            self.actions[title] = lambda: ps.start_title(code, ps.running_app_titleid)
        return "on", title or self.name

    def send(self, service, data):
        if not self.console.credential:
            raise ValueError("Pair with Second Screen in Add-ons first")
        if service == "turn_on":
            if not self.console.is_standby:
                raise ValueError("The PS4 must be in Rest Mode")
            return self.console.wakeup()
        if service == "turn_off":
            return self.console.standby()
        return super().send(service, data)


class Samsung(Remote):
    name, brand = "Samsung TV", "Samsung"
    keys = {"Home":"HOME", "Source":"SOURCE", "Up":"UP", "Down":"DOWN",
            "Left":"LEFT", "Right":"RIGHT", "OK":"ENTER", "Back":"RETURN",
            "Volume −":"VOLDOWN", "Mute":"MUTE", "Volume +":"VOLUP",
            "Play":"PLAY", "Pause":"PAUSE", "HDMI":"HDMI"}

    def __init__(self, host):
        super().__init__(host)
        self.file = Path(".tv-" + host)
        self.saved = json.loads(self.file.read_text()) if self.file.exists() else {}
        self.actions = {label: lambda k=k: self.key(k) for label, k in self.keys.items()}
        self.actions["Pair TV"] = lambda: self.key(None)

    def save(self):
        tmp = self.file.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.saved))
        tmp.replace(self.file)

    def poll(self):
        try:
            device = json.loads(request(self.host, 8001, "api/v2/"))["device"]
        except OSError:
            return "off", None
        mac = device.get("wifiMac")
        if mac and mac != self.saved.get("mac"):
            self.saved["mac"] = mac
            self.save()
        return ("on" if device.get("PowerState","on") == "on" else "off"), device.get("name")

    def key(self, key):
        import websocket
        # Pin the self-signed TV certificate before attaching a pairing token.
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_NONE
        with socket.create_connection((self.host, 8002), timeout=4) as raw:
            with ctx.wrap_socket(raw) as sock:
                fingerprint = hashlib.sha256(sock.getpeercert(binary_form=True)).hexdigest()
                if self.saved.get("cert", fingerprint) != fingerprint:
                    raise ValueError("TV certificate changed. Verify the device.")
                params = {"name": base64.b64encode(b"Hydrogen").decode()}
                if self.saved.get("token"):
                    params["token"] = self.saved["token"]
                url = f"wss://{self.host}:8002/api/v2/channels/samsung.remote.control?"
                ws = websocket.create_connection(url + urlencode(params), socket=sock,
                                                 timeout=25 if key is None else 4, redirect_limit=0)
                try:
                    event = json.loads(ws.recv())
                    if event.get("event") != "ms.channel.connect":
                        raise ValueError("Allow Hydrogen on your TV")
                    self.saved["cert"] = fingerprint
                    token = event.get("data", {}).get("token")
                    if token:
                        self.saved["token"] = token
                    self.save()
                    if key:
                        ws.send(json.dumps({"method":"ms.remote.control","params":{
                            "Cmd":"Click","DataOfCmd":"KEY_"+key,"Option":"false","TypeOfRemote":"SendRemoteKey"}}))
                finally:
                    ws.close()

    def send(self, service, data):
        if service == "turn_on":
            mac = os.getenv("TV_MAC") or self.saved.get("mac", "")
            mac = re.sub("[:-]", "", mac)
            if not re.fullmatch("[0-9a-fA-F]{12}", mac):
                raise ValueError("Set the TV MAC address under Add-ons")
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
                udp.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
                udp.sendto(bytes.fromhex("ff"*6 + mac*16), ("255.255.255.255", 9))
            return
        if service == "turn_off":
            if self.poll()[0] == "on":
                return self.key("POWER")
            return
        if service in ("play","pause","stop","mute"):
            return self.key(service.upper())
        return super().send(service, data)


def main(kind):
    os.umask(0o077)
    host = IPv4Address(os.environ["REMOTE_HOST"])
    if not host.is_private or host.is_loopback or host.is_link_local or host.is_unspecified:
        raise ValueError("Enter a LAN address")
    remote = {"ps4":PS4, "wiiu":WiiU, "samsungtv":Samsung}[kind](str(host))
    hub = Integration.from_env(kind)
    worker = ThreadPoolExecutor(max_workers=1)
    device = Device(kind, remote.name, manufacturer=remote.brand)
    previous = None

    def command(cmd):
        if cmd.unique_id != kind or remote.send(cmd.service, cmd.data) is False:
            raise ValueError("Device rejected command")

    @hub.on_command
    def handle(cmd):
        if kind == "samsungtv" and cmd.service == "select_source" and cmd.data.get("source") == "Pair TV":
            # The TV approval dialog can outlast the normal service timeout.
            def pair():
                hub.set_state(kind, "on", {"title": "Approve Hydrogen on your TV"})
                try:
                    command(cmd)
                    title = "TV paired"
                except Exception:
                    title = "Pairing failed. Check the TV permission prompt."
                hub.set_state(kind, "on", {"title": title})
            worker.submit(pair)
            return
        future = worker.submit(command, cmd)
        try:
            future.result(timeout=4.8)
        except Exception:
            future.cancel()
            raise ValueError("Remote command failed. Check power and pairing.") from None

    hub.connect()
    while True:
        try:
            state, title = worker.submit(remote.poll).result()
        except Exception as error:
            print("Device unavailable:", type(error).__name__, flush=True)
            state, title = "unavailable", None
        sources = list(remote.actions)
        if previous != sources:
            caps = {"sources": sources, "remote": True, "wake": kind != "wiiu",
                    "power": kind != "ps4" or bool(remote.console.credential)}
            hub.announce(device, [Entity(kind, "media_player", remote.name, capabilities=caps)])
            previous = sources
        hub.set_state(kind, state, {"title": title, "source": title})
        time.sleep(8)


if __name__ == "__main__":
    main(sys.argv[1])
