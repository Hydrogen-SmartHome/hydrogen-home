# 3. Major projects for Hydrogen

These proposals require new infrastructure, hardware support or substantial changes across the app. Energy monitoring is a good starting point because Hydrogen already stores historical sensor readings.

1. **Energy dashboard.** Track daily consumption and costs by device. Start with cumulative electricity meters, handle meter resets, then add solar generation and battery flows. [Home Assistant energy management](https://www.home-assistant.io/docs/energy/)
2. **Household presence and zones.** Associate trackers with people and trigger an away routine when the last person leaves. Include opt-in location sharing and a policy for stale reports. [Person](https://www.home-assistant.io/integrations/person/) · [Zone](https://www.home-assistant.io/integrations/zone/)
3. **Custom dashboards.** Build a visual editor for arranging controls, graphs and cameras. Save separate layouts for phones and wall panels, with a preview before publishing. [Home Assistant dashboards](https://www.home-assistant.io/dashboards/)
4. **Local voice control.** Start with typed commands that understand room and device names. Add optional local speech recognition and spoken replies, keeping the speech runtime separate from the core. [Home Assistant Assist](https://www.home-assistant.io/docs/assist/)
5. **Direct Zigbee pairing.** Support a USB coordinator and an in-app pairing flow. Start with a tested set of lights and sensors while keeping the existing Zigbee2MQTT route available. [Home Assistant ZHA](https://www.home-assistant.io/integrations/zha/)
6. **Matter controller.** Commission devices from setup codes and manage their connections locally. Begin with Wi-Fi plugs, then test Thread devices with a compatible border router. [Home Assistant Matter](https://www.home-assistant.io/integrations/matter/)

Other lists: [Quick wins](01-quick-wins.md) · [Medium projects](02-medium-projects.md)
