# Generates docs/openapi.json. Run: python3 docs/gen_openapi.py docs/openapi.json
import json, sys
R = lambda name: {"$ref": f"#/components/schemas/{name}"}
def body(schema, required=True): return {"required": required, "content": {"application/json": {"schema": schema}}}
def ok(schema=None, desc="OK", code="200"):
    r = {"description": desc}
    if schema is not None: r["content"] = {"application/json": {"schema": schema}}
    return {code: r}
NOC = {"204": {"description": "No content"}}
ERR = {"default": {"description": "Error", "content": {"application/json": {"schema": R("Error")}}}}
def op(summary, tag, resp, req=None, params=None, public=False, desc=None):
    o = {"summary": summary, "tags": [tag], "responses": {**resp, **ERR}}
    if req: o["requestBody"] = req
    if params: o["parameters"] = params
    if public: o["security"] = []
    if desc: o["description"] = desc
    return o
def p(name, desc="", schema=None, where="path", required=True):
    return {"name": name, "in": where, "required": required, "description": desc, "schema": schema or {"type": "string"}}
ID = [p("id")]
arr = lambda s: {"type": "array", "items": s}
obj = lambda props, req=None, extra=None: {"type": "object", "properties": props, **({"required": req} if req else {}), **(extra or {})}
S = {"type": "string"}; I = {"type": "integer"}; N = {"type": "number"}; B = {"type": "boolean"}
NS = {"type": ["string", "null"]}

schemas = {
 "Sigenergy": obj({"host":{"type":"string","format":"ipv4"},"port":{"type":"integer","minimum":1,"maximum":65535},"charger":{"type":["integer","null"],"minimum":1,"maximum":246},"enabled":B},["host","port","enabled"]),
 "Addon": obj({"id": S, "name": S, "description": S, "enabled": B, "status": S}),
 "Error": obj({"error": S}, ["error"]),
 "User": obj({"id": I, "username": S, "display_name": S, "is_admin": B}),
 "ApiToken": obj({"id": I, "name": S, "created_at": I, "last_used_at": {"type": ["integer", "null"]}}),
 "Location": obj({"name": S, "latitude": N, "longitude": N, "elevation": N, "timezone": NS, "unit_system": {"enum": ["metric", "imperial"]}}, ["name", "latitude", "longitude"]),
 "Floor": obj({"id": S, "name": S, "level": I, "icon": NS}),
 "FloorInput": obj({"name": S, "level": I, "icon": NS}, ["name"]),
 "Area": obj({"id": S, "name": S, "floor_id": NS, "icon": NS, "sort": I}),
 "AreaInput": obj({"name": S, "floor_id": NS, "icon": NS, "sort": I}, ["name"]),
 "Device": obj({"id": S, "integration": S, "unique_id": S, "name": S, "manufacturer": NS, "model": NS, "sw_version": NS, "area_id": NS, "created_at": I}),
 "EntityKind": {"enum": ["light", "switch", "sensor", "binary_sensor", "climate", "cover", "lock", "media_player", "camera"]},
 "Entity": obj({"id": S, "integration": S, "unique_id": S, "device_id": NS, "area_id": {"type": ["string", "null"], "description": "Explicit area"},
   "area": {"type": ["string", "null"], "description": "Effective area: own, else the device's"},
   "kind": R("EntityKind"), "name": S, "icon": NS, "device_class": NS, "unit": NS,
   "capabilities": {"type": "object", "description": "Kind-specific features, see docs/protocol.md"}, "hidden": B, "created_at": I}),
 "EntityPatch": obj({"name": S, "area_id": NS, "icon": NS, "hidden": B}),
 "DevicePatch": obj({"name": S, "area_id": NS}),
 "State": obj({"v": {"description": "State value (string, number or null)"}, "a": {"type": "object", "description": "Attributes"},
   "c": {"type": "integer", "description": "last_changed, unix ms"}, "u": {"type": "integer", "description": "last_updated, unix ms"}}),
 "StateDiff": obj({"v": {}, "a": {"type": "object", "description": "Changed or added attributes"}, "r": arr(S), "c": I, "u": I},
   extra={"description": "Wire diff. Missing keys are unchanged; `r` lists removed attribute keys."}),
 "Target": obj({"entity_id": {"oneOf": [S, arr(S)]}, "area_id": {"oneOf": [S, arr(S)]}}),
 "ServiceCall": {"allOf": [R("Target"), obj({"data": {"type": "object", "description": "Service data, e.g. {\"brightness_pct\": 60}"}})]},
 "CallResult": obj({"entity_id": S, "ok": B, "error": S}),
 "Automation": obj({"id": S, "name": S, "description": NS, "enabled": B, "mode": {"enum": ["restart", "single", "queued", "parallel"]},
   "triggers": arr({"type": "object", "description": "state | time | cron | sun | webhook | event, see docs/automations.md"}),
   "conditions": arr({"type": "object", "description": "state | numeric | time | sun | presence | and | or | not"}),
   "actions": arr({"type": "object", "description": "call | delay | wait | notify | scene | condition | lua"})}, ["name", "triggers", "actions"],
   extra={"additionalProperties": True, "description": "Unknown keys are kept, so editors can store their own metadata."}),
 "AutomationSummary": obj({"id": S, "config": R("Automation"), "last_triggered": {"type": ["integer", "null"]}, "running": I}),
 "Trace": obj({"id": I, "started": I, "finished": {"type": ["integer", "null"]}, "trigger": {"type": "object"},
   "outcome": {"enum": ["running", "ok", "error", "stopped", "cancelled", "skipped"]}, "error": S,
   "steps": arr(obj({"index": I, "action": S, "at": I, "ok": B, "detail": S}))}),
 "Scene": obj({"id": S, "name": S, "icon": NS, "created_at": I, "entities": {"type": "object", "additionalProperties": obj({"v": {}, "a": {"type": "object"}})}}),
 "Series": obj({"entity_id": S, "resolution": {"enum": ["raw", "5m", "1h"]},
   "points": arr(arr({})) | {"description": "raw: [ts, value]; 5m/1h: [ts, mean, min, max, last]"}}),

 "EnergyConfig": obj({k: arr(S) for k in ["grid_import", "grid_export", "solar", "battery_charge", "battery_discharge", "devices"]} | {"price": {"type": ["number", "null"]}, "export_price": {"type": ["number", "null"]}, "currency": NS}),
 "Person": obj({"id": S, "name": S, "user_id": {"type": ["integer", "null"]}, "trackers": arr(S), "share_location": B}),
 "Zone": obj({"id": S, "name": S, "latitude": N, "longitude": N, "radius_m": N}),
 "ZoneInput": obj({"name": S, "latitude": N, "longitude": N, "radius_m": N}, ["name", "latitude", "longitude", "radius_m"]),
 "PresenceSettings": obj({"home_radius_m": N, "stale_after_min": I, "stale_is_away": B}),
 "Card": obj({"id": S, "type": {"enum": ["entity", "history", "camera", "scene", "heading", "energy", "people"]}, "entity_id": S, "scene_id": S, "title": S, "hours": I, "w": I, "h": I}, ["id", "type"]),
 "Layouts": obj({"phone": arr(R("Card")), "panel": arr(R("Card")), "panel_columns": {"type": "integer", "minimum": 2, "maximum": 8}}),
 "Dashboard": obj({"id": S, "name": S, "icon": NS, "draft": R("Layouts"), "published": {"oneOf": [R("Layouts"), {"type": "null"}]}, "updated_at": I, "published_at": {"type": ["integer", "null"]}, "unpublished_changes": B}),
 "DashboardSummary": obj({"id": S, "name": S, "icon": NS, "published": B, "unpublished_changes": B, "updated_at": I, "published_at": {"type": ["integer", "null"]}}),
}

paths = {
 "/api/energy": {"get": op("Energy use for a day, week, month or year", "energy", ok(obj({"period": S, "date": S, "edges": arr(I), "now": I, "configured": B,
   "series": {"type": "object", "additionalProperties": arr(N), "description": "kWh per bucket: grid_import, grid_export, solar, battery_charge, battery_discharge, consumption"},
   "totals": {"type": "object", "additionalProperties": {"type": ["number", "null"]}}, "price": {"type": ["number", "null"]}, "export_price": {"type": ["number", "null"]}, "currency": S,
   "devices": arr(obj({"entity_id": S, "name": S, "kwh": N, "cost": {"type": ["number", "null"]}, "series": arr(N)}))})),
   params=[p("period", where="query", required=False, schema={"enum": ["day", "week", "month", "year"]}), p("date", "YYYY-MM-DD, default today", where="query", required=False)],
   desc="Usage is the sum of increases between meter readings. A drop below 90% of the previous reading is a meter reset.")},
 "/api/sigenergy": {"get":op("Read Sigenergy connection settings (admin)","energy",ok({"anyOf":[R("Sigenergy"),{"type":"null"}]})),
   "put":op("Test and save local Sigenergy settings (admin)","energy",ok(R("Sigenergy")),body(R("Sigenergy")))},
 "/api/energy/config": {"get": op("Read the energy meter setup", "energy", ok(R("EnergyConfig"))),
   "put": op("Choose energy meters and prices (admin)", "energy", ok(R("EnergyConfig")), body(R("EnergyConfig")))},
 "/api/energy/meters": {"get": op("Sensors that can be energy meters", "energy", ok(arr(obj({"entity_id": S, "name": S, "unit": S, "device_class": NS}))))},
 "/api/presence": {"get": op("People, zones and presence settings", "presence", ok(obj({"people": arr(R("Person")), "zones": arr(R("Zone")), "settings": R("PresenceSettings"), "anyone_home": {"type": ["boolean", "null"]}})))},
 "/api/presence/people": {"post": op("Add a person (admin)", "presence", ok(R("Person")), body(obj({"name": S, "user_id": {"type": ["integer", "null"]}, "trackers": arr(S)}, ["name"])))},
 "/api/presence/people/{id}": {"put": op("Edit a person (admin)", "presence", ok(R("Person")), body(obj({"name": S, "user_id": {"type": ["integer", "null"]}, "trackers": arr(S)}, ["name"])), ID),
   "delete": op("Remove a person (admin)", "presence", ok(obj({"deleted": S})), params=ID)},
 "/api/presence/zones": {"post": op("Add a zone (admin)", "presence", ok(R("Zone")), body(R("ZoneInput")))},
 "/api/presence/zones/{id}": {"put": op("Edit a zone (admin)", "presence", ok(R("Zone")), body(R("ZoneInput")), ID),
   "delete": op("Delete a zone (admin)", "presence", ok(obj({"deleted": S})), params=ID)},
 "/api/presence/settings": {"put": op("Change presence rules (admin)", "presence", ok(R("PresenceSettings")), body(R("PresenceSettings")))},
 "/api/presence/sharing": {"put": op("Turn sharing of your own location on or off", "presence", ok(obj({"person": S, "share_location": B})), body(obj({"share": B}, ["share"])),
   desc="Only the person linked to the signed-in account can change this. Turning it off deletes the stored position.")},
 "/api/presence/location": {"post": op("Report your current position", "presence", ok(obj({"place": S})), body(obj({"latitude": N, "longitude": N, "accuracy": N}, ["latitude", "longitude"])),
   desc="Requires a linked person with sharing turned on; otherwise 403.")},
 "/api/presence/away-routine": {"post": op("Create an editable away routine automation (admin)", "presence", ok(obj({"id": S})))},
 "/api/dashboards": {"get": op("List dashboards", "dashboards", ok(arr(R("DashboardSummary"))), desc="Non-admins only see published dashboards."),
   "post": op("Create a dashboard (admin)", "dashboards", ok(R("Dashboard"), code="201"), body(obj({"name": S, "icon": NS, "copy_from": S}, ["name"])))},
 "/api/dashboards/{id}": {"get": op("Read a dashboard", "dashboards", ok(R("Dashboard")), params=ID, desc="The draft is only included for admins."),
   "put": op("Rename a dashboard or save its draft (admin)", "dashboards", ok(R("DashboardSummary")), body(obj({"name": S, "icon": NS, "draft": R("Layouts")})), ID),
   "delete": op("Delete a dashboard (admin)", "dashboards", NOC, params=ID)},
 "/api/dashboards/{id}/publish": {"post": op("Publish the draft (admin)", "dashboards", ok(R("DashboardSummary")), params=ID)},
 "/api/dashboards/{id}/discard": {"post": op("Reset the draft to the published version (admin)", "dashboards", ok(R("DashboardSummary")), params=ID)},
 "/api/integrations/{name}/actions/{action}": {"post": op("Run an integration action (admin)", "system", ok(obj({"result": {}})),
   body(obj({"data": {"type": "object"}, "timeout_s": {"type": "integer", "minimum": 1, "maximum": 300}}), required=False),
   [p("name", "Integration name"), p("action", "e.g. permit_join, commission")],
   desc="Sent to the integration on h2/<name>/action. See docs/protocol.md#actions.")},
 "/api/helpers": {"post": op("Create a helper or edit one by id (admin)", "registry", ok(R("Entity")), body(obj({
   "id": S, "name": S, "type": {"enum":["group","schedule","timer","calculation"]},
   "members": arr(S), "all": B, "operation": {"enum":["average","sum","difference"]},
   "seconds": {"type":"integer","minimum":1,"maximum":604800},
   "blocks": arr(obj({"day":I,"start":I,"end":I},["day","start","end"]))
 },["name","type"])), desc="Weekly blocks use Monday = 0 and local minutes, with exclusive end. Timers start on creation.")},
 "/api/helpers/{id}": {"delete": op("Delete a helper (admin)", "registry", ok(B), params=ID)},
 "/api/helpers/{id}/{action}": {"post": op("Control a timer", "registry", ok(R("Entity")), params=ID+[p("action",schema={"enum":["start","pause","resume","extend","cancel"]})],desc="Extend adds one minute.")},
 "/api/shopping": {
   "get": op("Read the shared shopping list", "system", ok(arr(obj({"id":I,"name":S,"done":B})))),
   "post": op("Add an item or reopen an existing one", "system", ok(B), body(obj({"name":S},["name"])))},
 "/api/shopping/{id}": {"put": op("Check, uncheck or remove an item", "system", ok(B), body({"oneOf":[obj({"done":B},["done"]),obj({"remove":{"enum":[True]}},["remove"])]}), [p("id",schema=I)])},
 "/api/marketplace": {"get": op("Browse the add-on marketplace (admin)", "system", ok(obj({"source": S, "digest": S, "items": arr(obj({"id": S, "name": S, "description": S, "version": S, "command": S, "args": arr(S)}))})))},
 "/api/marketplace/{id}": {"post": op("Install a disabled add-on (admin)", "system", ok(arr(R("Addon"))), body(obj({"digest": S}, ["digest"])), ID)},
 "/api/addons": {"get": op("List local add-ons (admin)", "system", ok(arr(R("Addon"))))},
 "/api/addons/{id}": {"put": op("Enable or disable an add-on (admin)", "system", ok(arr(R("Addon"))), body(obj({"enabled": B}, ["enabled"])), ID)},
 "/api/house/design": {
   "get": op("Shared dashboard house design or null", "system", ok({"type":["object","null"]})),
   "put": op("Save house design or reset with null (admin)", "system", NOC, body({"type":["object","null"]}))},
 "/api/house/{file}": {"get": op("Get private energy dashboard house assets", "system",
     {"200": {"description": "Power flow paths and attribution (null when absent), rendered image or 3D model",
              "content": {"application/json": {}, "image/webp": {}, "model/gltf-binary": {}}}},
     params=[{"name": "file", "in": "path", "required": True, "schema": {"type": "string", "enum": ["house.json", "house.webp", "house.glb"]}}])},
 "/api/health": {"get": op("Liveness and version", "system", ok(obj({"ok": B, "version": S, "uptime_s": I})), public=True)},
 "/api/openapi.json": {"get": op("This document", "system", ok({"type": "object"}), public=True)},
 "/metrics": {"get": op("Prometheus metrics", "system", {"200": {"description": "text/plain exposition format"}}, public=True)},
 "/api/onboarding": {"get": op("Onboarding progress", "onboarding", ok(obj({"user_created": B, "location_set": B, "done": B})), public=True)},
 "/api/onboarding/user": {"post": op("Create the first admin user", "onboarding", ok(obj({"user": R("User")}), "Created; sets the session cookie", "201"),
     body(obj({"username": S, "password": S, "display_name": S}, ["username", "password"])), public=True, desc="Only allowed while no users exist (409 otherwise).")},
 "/api/onboarding/complete": {"post": op("Mark onboarding finished", "onboarding", NOC)},
 "/api/auth/login": {"post": op("Sign in", "auth", ok(obj({"user": R("User")}), "Signed in; sets the h2_session cookie"),
     body(obj({"username": S, "password": S}, ["username", "password"])), public=True, desc="Rate limited per client: 10 failures per 5 minutes.")},
 "/api/auth/logout": {"post": op("Sign out", "auth", NOC, public=True)},
 "/api/auth/me": {"get": op("Current user", "auth", ok(R("User")))},
 "/api/auth/password": {"post": op("Change password (signs out other sessions)", "auth", NOC, body(obj({"current": S, "new": S}, ["current", "new"])))},
 "/api/auth/tokens": {
   "get": op("List API tokens", "auth", ok(arr(R("ApiToken")))),
   "post": op("Create a long-lived API token", "auth", ok(obj({"token": {"type": "string", "description": "Shown once"}, "meta": R("ApiToken")}), "Created", "201"), body(obj({"name": S}, ["name"])))},
 "/api/auth/tokens/{id}": {"delete": op("Revoke an API token", "auth", NOC, params=[p("id", schema=I)])},
 "/api/users": {
   "get": op("List users (admin)", "auth", ok(arr(R("User")))),
   "post": op("Create a user (admin)", "auth", ok(R("User"), "Created", "201"), body(obj({"username": S, "password": S, "display_name": S, "is_admin": B}, ["username", "password"])))},
 "/api/config": {"get": op("Instance configuration", "config", ok(obj({"location": {"oneOf": [R("Location"), {"type": "null"}]}, "onboarded": B, "version": S})))},
 "/api/config/location": {"put": op("Set home location (admin)", "config", ok(R("Location")), body(R("Location")))},
 "/api/bootstrap": {"get": op("Everything the UI needs on load", "registry", ok(obj({"user": R("User"), "config": {"type": "object"},
     "floors": arr(R("Floor")), "areas": arr(R("Area")), "devices": arr(R("Device")), "entities": arr(R("Entity")),
     "states": {"type": "object", "additionalProperties": R("State")}, "services": {"type": "object", "additionalProperties": arr(S)}})))},
 "/api/states": {"get": op("All current states", "state", ok({"type": "object", "additionalProperties": R("State")}))},
 "/api/states/{id}": {"get": op("One entity's state", "state", ok(R("State")), params=ID)},
 "/api/entities": {"get": op("List entities", "registry", ok(arr(R("Entity"))))},
 "/api/entities/{id}": {
   "get": op("Get an entity", "registry", ok(R("Entity")), params=ID),
   "patch": op("Rename, move, hide an entity (admin)", "registry", ok(R("Entity")), body(R("EntityPatch")), ID),
   "delete": op("Remove an entity (admin)", "registry", NOC, params=ID)},
 "/api/devices": {"get": op("List devices", "registry", ok(arr(R("Device"))))},
 "/api/devices/{id}": {
   "patch": op("Rename or move a device (admin)", "registry", ok(R("Device")), body(R("DevicePatch")), ID),
   "delete": op("Remove a device and its entities (admin)", "registry", NOC, params=ID)},
 "/api/areas": {
   "get": op("List areas (rooms)", "registry", ok(arr(R("Area")))),
   "post": op("Create an area (admin)", "registry", ok(R("Area"), "Created", "201"), body(R("AreaInput")))},
 "/api/areas/{id}": {
   "put": op("Update an area (admin)", "registry", ok(R("Area")), body(R("AreaInput")), ID),
   "delete": op("Delete an area (admin)", "registry", NOC, params=ID)},
 "/api/floors": {
   "get": op("List floors", "registry", ok(arr(R("Floor")))),
   "post": op("Create a floor (admin)", "registry", ok(R("Floor"), "Created", "201"), body(R("FloorInput")))},
 "/api/floors/{id}": {
   "put": op("Update a floor (admin)", "registry", ok(R("Floor")), body(R("FloorInput")), ID),
   "delete": op("Delete a floor (admin)", "registry", NOC, params=ID)},
 "/api/services": {"get": op("Services per entity kind", "services", ok({"type": "object", "additionalProperties": arr(S)}))},
 "/api/services/{domain}/{service}": {"post": op("Call a service", "services",
     {**ok(obj({"results": arr(R("CallResult"))}), "All targets succeeded"), "207": {"description": "Some targets failed", "content": {"application/json": {"schema": obj({"results": arr(R("CallResult"))})}}}},
     body(R("ServiceCall")), [p("domain", "Entity kind, e.g. light"), p("service", "e.g. turn_on, toggle, set_position")],
     desc="Waits for the integration to acknowledge each command (5 s timeout). `toggle` is resolved by the core from current state. Light data accepts brightness (0-255), brightness_pct, color_temp_k, hs [h, s], transition (s).")},
 "/api/history/{id}": {"get": op("Entity history", "history", ok(R("Series")), params=[p("id"),
     p("start", "Unix ms, default 24 h before end", I, "query", False), p("end", "Unix ms, default now", I, "query", False),
     p("resolution", "Force raw, 5m or 1h; default picks by age of start", {"enum": ["raw", "5m", "1h"]}, "query", False)])},
 "/api/automations": {
   "get": op("List automations", "automations", ok(arr(R("AutomationSummary")))),
   "post": op("Create an automation (admin)", "automations", ok(R("AutomationSummary"), "Created", "201"), body(R("Automation")),
     desc="The JSON is stored exactly as sent (plus its id), so visual and code editors round-trip without loss.")},
 "/api/automations/validate": {"post": op("Check an automation without saving", "automations", ok(obj({"ok": B, "error": S})), body(R("Automation")))},
 "/api/automations/{id}": {
   "get": op("Get an automation", "automations", ok(R("AutomationSummary")), params=ID),
   "put": op("Replace an automation (admin)", "automations", ok(R("AutomationSummary")), body(R("Automation")), ID),
   "delete": op("Delete an automation (admin)", "automations", NOC, params=ID)},
 "/api/automations/{id}/run": {"post": op("Run now", "automations", {"202": {"description": "Started"}}, body(obj({"skip_conditions": B}), False), ID)},
 "/api/automations/{id}/traces": {"get": op("Last 10 runs with per-step results", "automations", ok(arr(R("Trace"))), params=ID)},
 "/api/webhook/{id}": {"post": op("Fire webhook triggers", "automations", {"202": {"description": "At least one automation ran"}, "404": {"description": "No automation uses this webhook"}},
     body({"type": "object"}, False), ID, public=True, desc="No session needed: the webhook id is the secret. The JSON body is available to the automation as trigger.data.")},
 "/api/notifications": {"get": op("Recent notifications from automations", "automations", ok(arr(obj({"at": I, "title": NS, "message": S, "source": S}))))},
 "/api/scenes": {
   "get": op("List scenes", "scenes", ok(arr(R("Scene")))),
   "post": op("Create a scene from the current state of entities (admin)", "scenes", ok(R("Scene"), "Created", "201"), body(obj({"name": S, "icon": NS, "entity_ids": arr(S)}, ["name", "entity_ids"])))},
 "/api/scenes/{id}": {
   "put": op("Replace a scene (admin)", "scenes", ok(R("Scene")), body(R("Scene")), ID),
   "delete": op("Delete a scene (admin)", "scenes", NOC, params=ID)},
 "/api/scenes/{id}/apply": {"post": op("Apply a scene", "scenes", ok(obj({"results": arr(R("CallResult"))})), body(obj({"transition": {"type": "number", "description": "Light fade in seconds"}}), False), ID)},
 "/api/backup": {"get": op("Download a backup (admin)", "system", {"200": {"description": "A .h2backup file (gzipped tar: manifest, SQLite snapshot, MQTT users)", "content": {"application/gzip": {}}}})},
 "/api/backup/restore": {"post": op("Restore a backup (admin)", "system", ok(obj({"restarting": B})),
     {"required": True, "content": {"application/octet-stream": {"schema": {"type": "string", "format": "binary"}}}},
     desc="The archive is checked and staged, then Hydrogen restarts itself to apply it. The previous database is kept as hydrogen.before-restore-<time>.db.")},
 "/api/ws": {"get": op("WebSocket: state diffs and service calls", "state", {"101": {"description": "Switching protocols"}},
     desc="See docs/websocket.md. Server sends hello, a snapshot, then coalesced diffs every 50 ms as {\"t\":\"s\",\"d\":{id: StateDiff|null}}.")},
}

spec = {
 "openapi": "3.1.0",
 "info": {"title": "Hydrogen API", "version": "0.1.0", "description": "Everything the Hydrogen UI does goes through this API. Authenticate with the h2_session cookie (from /api/auth/login) or `Authorization: Bearer h2_...` API tokens."},
 "servers": [{"url": "/"}],
 "security": [{"session": []}, {"bearer": []}],
 "components": {"securitySchemes": {"session": {"type": "apiKey", "in": "cookie", "name": "h2_session"}, "bearer": {"type": "http", "scheme": "bearer"}}, "schemas": schemas},
 "paths": paths,
}
json.dump(spec, open(sys.argv[1], "w"), indent=1)
