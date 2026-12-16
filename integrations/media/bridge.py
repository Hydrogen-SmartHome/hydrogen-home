"""Run one Hydrogen media integration per process."""
import argparse
import hashlib
import json
import logging
import os
import time
from urllib.parse import quote, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

from hydrogen_sdk import Device, Entity, Integration


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def api(service):
    prefix = service.upper()
    base = os.environ[prefix + "_URL"].rstrip("/")
    parts = urlsplit(base)
    if parts.scheme not in ("http", "https") or not parts.hostname or parts.username or parts.query or parts.fragment:
        raise SystemExit("Expected an HTTP(S) server URL with optional base path")
    token = os.environ[prefix + "_TOKEN"]
    auth = f'MediaBrowser Token="{token}"' if service == "jellyfin" else f"Bearer {token}"

    def request(path, method="GET"):
        req = Request(base + path, method=method)
        req.add_unredirected_header("Authorization", auth)
        with build_opener(NoRedirect).open(req, timeout=4) as response:
            if method == "GET":
                return json.load(response)

    return request


class Audiobookshelf:
    def __init__(self, hub, request):
        self.hub, self.request = hub, request
        hub.announce(Device("books", "Audiobookshelf"), [
            Entity("book", "sensor", "Audiobookshelf · Continue listening"),
            Entity("progress", "sensor", "Audiobookshelf · Book progress", unit="%"),
        ])

    def poll(self):
        items = self.request("/api/me/items-in-progress")["libraryItems"]
        book = max((i for i in items if i["mediaType"] == "book"),
                   key=lambda i: i["progressLastUpdate"], default=None)
        if book is None:
            self.hub.set_state("book", "No book in progress")
            self.hub.set_state("progress", "unknown")
            return
        progress = self.request("/api/me/progress/" + quote(book["id"], safe=""))
        percent = round(progress["progress"] * 100, 1)
        self.hub.set_state("book", book["media"]["metadata"]["title"])
        self.hub.set_state("progress", percent)

    def offline(self):
        for uid in ("book", "progress"):
            self.hub.set_state(uid, "unavailable")


class Jellyfin:
    commands = {"play": "Unpause", "pause": "Pause", "stop": "Stop",
                "previous": "PreviousTrack", "next": "NextTrack"}

    def __init__(self, hub, request):
        self.hub, self.request = hub, request
        self.players = set()
        self.sessions = {}
        hub.on_command(self.command)

    def poll(self):
        sessions = {}
        online = set()
        for client in self.request("/Sessions"):
            if not client.get("SupportsRemoteControl") or not client.get("DeviceId"):
                continue
            uid = "player-" + hashlib.sha256(client["DeviceId"].encode()).hexdigest()[:20]
            online.add(uid)
            if uid not in self.players:
                name = "Jellyfin · " + client["DeviceName"]
                self.hub.announce(Device(uid, name), [Entity(uid, "media_player", name)])
                self.players.add(uid)
            item = client.get("NowPlayingItem") or {}
            state = "idle"
            if item:
                sessions[uid] = client["Id"]
                state = "paused" if client["PlayState"].get("IsPaused") else "playing"
            self.hub.set_state(uid, state, {
                "title": item.get("Name"),
                "artist": item.get("SeriesName") or ", ".join(item.get("Artists") or []) or None,
            })
        for uid in self.players - online:
            self.hub.set_state(uid, "unavailable")
        self.sessions = sessions

    def offline(self):
        self.sessions = {}
        for uid in self.players:
            self.hub.set_state(uid, "unavailable")

    def command(self, cmd):
        session = self.sessions.get(cmd.unique_id)
        if not session:
            raise ValueError("Start playback in Jellyfin first")
        if cmd.service not in self.commands:
            raise ValueError("Unsupported Jellyfin command")
        self.request(f"/Sessions/{quote(session, safe='')}/Playing/{self.commands[cmd.service]}", "POST")


def main():
    services = {"jellyfin": Jellyfin, "audiobookshelf": Audiobookshelf}
    parser = argparse.ArgumentParser()
    parser.add_argument("service", choices=services)
    service = parser.parse_args().service
    hub = Integration.from_env(service)
    bridge = services[service](hub, api(service))
    hub.connect()
    try:
        while True:
            try:
                bridge.poll()
            except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
                logging.warning("%s poll failed (%s)", service, getattr(error, "code", type(error).__name__))
                bridge.offline()
            time.sleep(5 if service == "jellyfin" else 30)
    except KeyboardInterrupt:
        pass
    finally:
        hub.shutdown()


if __name__ == "__main__":
    main()
