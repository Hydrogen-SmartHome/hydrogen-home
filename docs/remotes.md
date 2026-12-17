# Living room remotes

Each add-on manages one device. Use **Settings → Add-ons → Browse** to install, then **Set up** to enter a private IPv4 address. Open the media player from the dashboard to use its remote. Use a reserved DHCP address so controls keep targeting the same device.

The host needs MQTT and a Python environment with the Hydrogen SDK. Install the optional remote dependencies in the shared environment with `.venv/bin/python -m pip install ./sdk/python -r integrations/ps4/requirements.txt`. Replace `ps4` with `samsungtv` or `wiiu` if that is the remote you installed. The console or TV must be on the local network.

## Samsung Smart TV

For compatible Tizen TVs, turn on the TV and choose **Pair TV** in the remote. Approve Hydrogen on the TV. The local API uses TCP 8001 and 8002. The add-on remembers the token and certificate in its private installation folder. If the certificate changes, verify the TV before removing its local pairing file. The volume buttons adjust one step per press. Source opens the input picker. Enable Power On with Mobile or network standby on the TV for Wake-on-LAN. Enter the wired adapter MAC if automatic detection returns the wireless address.

## PlayStation 4

The IP alone enables status monitoring. Control requires a Second Screen credential from your own paired setup and the eight-digit PIN shown under **Settings → Mobile App Connection Settings → Add Device** for initial linking. Never enter your PSN password. The PIN is submitted once per setup attempt. Enable internet connectivity and network wake in Rest Mode settings for wake. Off requests Rest Mode. Titles seen while the add-on is running can be launched again. Switching games can close the active game.

## Nintendo Wii U

Requires [Aroma with Ristretto](https://github.com/wiiu-smarthome/Ristretto) on a trusted LAN. Port 8572 is the default. The remote shows the active title and refreshes the installed title list every two minutes. Launching another title or powering down may lose unsaved progress. The console cannot wake over LAN. Ristretto can become unavailable in Wii mode or while system menus are open. Close those menus before issuing commands.

## Automation

Use media_player.select_source with the exact displayed button or game name as the source. Nintendo supports turn_off only for power. Samsung also accepts mute, play, pause and stop. Unreachable Samsung TVs are shown as off so wake remains available.
