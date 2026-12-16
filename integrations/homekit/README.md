# Apple Home and Siri

Run the bridge alongside Hydrogen on an always-on computer on your home network with Node.js 22. Start Hydrogen first.

1. In Hydrogen Settings, create a dedicated API token named Apple Home.
2. Install the bridge dependencies once with `npm ci --prefix integrations/homekit`.
3. Open **Settings → Add-ons → Apple Home & Siri → Set up**. Paste the token and select **Save and enable**.
4. In Apple Home on your iPhone, tap **+ → Add Accessory → More options**. Choose Hydrogen and enter the pairing code from integrations/homekit/pairing/identity.json. Apple may show an uncertified accessory warning.
5. Assign rooms and distinct names. Try “Hey Siri, set the floor lamp to 40 percent” or “Hey Siri, close the bedroom blinds.”

Keep the bridge running. Managed mode restarts automatically with Hydrogen. Disable and re-enable after adding or removing devices. Keep the private pairing directory secure. If discovery fails, check that multicast DNS and TCP port 51826 are allowed on your LAN.

## Device selection

By default, the bridge shares visible lights, switches, covers, media player power switches and Celsius thermostats with supported modes. State refreshes every two seconds. Locks are opt-in. To share only specific devices, enter their comma-separated IDs in the Entity IDs field. Explicit selections include hidden devices and allow Apple Home users to operate selected locks.

Example: `light.floor_lamp,cover.bedroom,lock.front_door`.
