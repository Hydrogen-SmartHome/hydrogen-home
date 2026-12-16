# Jellyfin and Audiobookshelf

From the repository root, install the Python runtime dependencies once with
`python3 -m venv .venv` and `.venv/bin/pip install ./sdk/python`. Start Hydrogen
from the repository root. Hydrogen supplies the MQTT connection automatically.

Open **Settings → Add-ons** and choose **Set up** next to either service.
Enter the server URL including any base path and the API token. Use a Jellyfin
API key or an Audiobookshelf token for the listener you want to track.
Select **Save and enable**. Media titles are visible to other Hydrogen users.

## Jellyfin

Open a remote-controllable client and start playback there. Look under
devices without a room and assign the player to its room. Every five seconds
the bridge checks sessions for all users. Play resumes a paused session.
Pause, next, previous and stop depend on client support. Stop is available
through Hydrogen service calls. The bridge does not browse the library.

## Audiobookshelf

Two read-only sensors show the most recently updated unfinished book and
its completion percentage. They refresh every 30 seconds. Podcasts are skipped.

Run tests with `.venv/bin/python -m unittest discover -s integrations/media`.
