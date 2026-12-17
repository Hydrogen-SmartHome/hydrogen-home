# 2. Medium projects for Hydrogen

These proposals need persisted settings or new automation behavior. Start with reusable groups so dashboards and automations can share the same device selections.

1. **Device groups.** Create an “All downstairs lights” control spanning several rooms. Let the user decide whether the group appears on when any member or every member is on. [Home Assistant Group](https://www.home-assistant.io/integrations/group/)
2. **Weekly schedules.** Draw heating or quiet-hour blocks on a weekly calendar. Make the current schedule available as an automation condition and use the home’s time zone. [Home Assistant Schedule](https://www.home-assistant.io/integrations/schedule/)
3. **Countdown timers.** Add a bathroom fan timer that can be paused, extended or canceled. Store the deadline so a restart doesn’t reset it. [Home Assistant Timer](https://www.home-assistant.io/integrations/timer/)
4. **Automation templates.** Offer a “Motion light after sunset” recipe. Ask for the sensor, lights and delay, then generate an editable automation using the existing editor. [Home Assistant blueprints](https://www.home-assistant.io/docs/automation/using_blueprints/)
5. **Calculated sensors.** Let users combine readings through a form, starting with averages, sums and differences. For example, show the temperature difference between upstairs and downstairs. [Home Assistant Template](https://www.home-assistant.io/integrations/template/)
6. **Shared shopping list.** Sync household items across phones and the wall panel. Allow automations to add an item when a supply sensor reports a low level. [Home Assistant Shopping list](https://www.home-assistant.io/integrations/shopping_list/)

Other lists: [Quick wins](01-quick-wins.md) · [Major projects](03-major-projects.md)
