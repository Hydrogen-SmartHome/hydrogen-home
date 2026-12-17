# Sigenergy energy flow

In **Settings → Add-ons**, open **Browse** and install **Sigenergy**. Under **Installed**, choose **Set up**. Existing connections migrate automatically with their enabled state, sensor IDs and meter history intact.

Enter the local IPv4 address of the Sigenergy plant controller and its Modbus TCP port (usually 502). The controller must be reachable from Hydrogen with Modbus TCP enabled. Add the charger's unit ID only if you have a compatible AC charger on this Modbus connection.

**Save and enable** checks the plant before saving. Hydrogen reads the plant every five seconds. Choose **Customize house** on the installed add-on to edit the shared artwork. Energy shows the house when enabled. Home shows it when live data arrives. **Disable** stops polling and hides both cards without deleting the design.

- Positive grid power means importing. Negative means exporting.
- Positive battery power means charging. Negative means discharging.
- Home demand is estimated from plant AC power plus grid imports minus exports. Separate generators, other inverters or meters in a different position can affect this estimate.
- Battery percentage is state of charge. Charger status and power are optional. Missing registers stay unavailable.
- Under **Energy → Meters**, select Sigenergy's cumulative solar, grid import and export, and battery charge and discharge sensors for historical reports if the controller supports them. Avoid counting the same meter twice.

The native add-on runs inside Hydrogen without MQTT or a separate runtime. It supports one plant. It uses read-only Modbus function 04, plant unit 247, optional charger units 1–246 and the newer cumulative energy counters in [Sigenergy Modbus Protocol](https://www.sigenergy.com/uploads/us_download/1755488219226583.pdf). No cloud credentials are required.
