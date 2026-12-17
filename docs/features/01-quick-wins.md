# 1. Quick wins for Hydrogen

These proposals reuse existing APIs and controls. Start with favorites to make frequently used devices accessible without opening a room.

1. **Favorite devices.** Let people pin a lamp, thermostat or lock to the top of Home. Reuse device tiles and save the order on the current browser. [Home Assistant dashboards](https://www.home-assistant.io/dashboards/)
2. **Scene shortcuts.** Add a row of one-tap actions such as Movie Night and Good Morning. Use the existing scenes API and report failures for individual devices. [Home Assistant dashboards](https://www.home-assistant.io/dashboards/)
3. **Live activity feed.** Show recent changes in plain language, such as “Kitchen lights turned on at 18:42.” Start with events received while the dashboard is open and offer a room filter. [Home Assistant Activity](https://www.home-assistant.io/integrations/logbook/)
4. **Room health summary.** List unavailable devices by room and link to their controls. Separate a disconnected integration from individual device failures so users can spot a common cause. [Home Assistant Repairs](https://www.home-assistant.io/integrations/repairs/)
5. **Compare sensor histories.** Overlay temperature readings from two rooms for the last day. Reuse the history endpoint and only compare sensors with matching units. [Home Assistant dashboards](https://www.home-assistant.io/dashboards/)

Next up: [Medium projects](02-medium-projects.md) · [Major projects](03-major-projects.md)
