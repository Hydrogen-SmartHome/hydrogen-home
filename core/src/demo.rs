//! In-process demo integration: a small virtual home for trying the UI and
//! for benchmarks. Enabled with `--demo`.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::TimeZone;
use serde_json::{json, Map, Value};

use crate::integration::{announce, report_state, Announcement, StateReport};
use crate::model::EntityKind;
use crate::registry::{DeviceSpec, EntitySpec};
use crate::services::Command;
use crate::App;

pub const NAME: &str = "demo";

struct Spec {
    room: &'static str,
    uid: &'static str,
    name: &'static str,
    kind: EntityKind,
    device_class: Option<&'static str>,
    unit: Option<&'static str>,
    caps: Value,
    value: Value,
    attrs: Value,
}

fn home() -> Vec<Spec> {
    use EntityKind::*;
    let light_caps = json!({"brightness": true, "color_temp_k": [2200, 6500], "color": "hs"});
    let dim_caps = json!({"brightness": true});
    let s = |room, uid, name, kind, dc, unit, caps: Value, value: Value, attrs: Value| Spec {
        room, uid, name, kind, device_class: dc, unit, caps, value, attrs,
    };
    vec![
        s("Living Room", "lr_ceiling", "Ceiling", Light, None, None, light_caps.clone(), json!("on"), json!({"brightness": 180, "color_temp_k": 2700, "color_mode": "color_temp"})),
        s("Living Room", "lr_floor", "Floor Lamp", Light, None, None, dim_caps.clone(), json!("off"), json!({"brightness": 120})),
        s("Living Room", "lr_temp", "Temperature", Sensor, Some("temperature"), Some("°C"), json!({}), json!(21.4), json!({})),
        s("Living Room", "lr_hum", "Humidity", Sensor, Some("humidity"), Some("%"), json!({}), json!(44), json!({})),
        s("Living Room", "lr_blinds", "Blinds", Cover, Some("blind"), None, json!({"position": true}), json!("open"), json!({"position": 100})),
        s("Living Room", "lr_tv", "TV", MediaPlayer, Some("tv"), None, json!({"volume": true, "sources": ["HDMI 1", "HDMI 2", "Apps"]}), json!("off"), json!({"volume": 0.3, "source": "Apps"})),
        s("Kitchen", "k_main", "Kitchen Lights", Light, None, None, dim_caps.clone(), json!("off"), json!({"brightness": 255})),
        s("Kitchen", "k_coffee", "Coffee Machine", Switch, Some("outlet"), None, json!({}), json!("off"), json!({"power_w": 0})),
        s("Kitchen", "k_temp", "Temperature", Sensor, Some("temperature"), Some("°C"), json!({}), json!(22.1), json!({})),
        s("Kitchen", "k_window", "Window", BinarySensor, Some("window"), None, json!({}), json!("off"), json!({})),
        s("Hallway", "h_motion", "Motion", BinarySensor, Some("motion"), None, json!({}), json!("off"), json!({})),
        s("Hallway", "h_light", "Hallway Lights", Light, None, None, light_caps, json!("off"), json!({"brightness": 200, "hs": [30, 60], "color_mode": "hs"})),
        s("Hallway", "h_door", "Front Door", Lock, None, None, json!({}), json!("locked"), json!({})),
        s("Hallway", "h_door_contact", "Front Door", BinarySensor, Some("door"), None, json!({}), json!("off"), json!({})),
        s("Bedroom", "b_thermostat", "Thermostat", Climate, None, Some("°C"), json!({"modes": ["off", "heat", "auto"], "min_temp": 5, "max_temp": 30, "step": 0.5}), json!("heat"), json!({"current_temperature": 19.5, "temperature": 20.5, "hvac_action": "heating"})),
        s("Bedroom", "b_bedside", "Bedside Lamp", Light, None, None, dim_caps, json!("off"), json!({"brightness": 60})),
        s("Bedroom", "b_temp", "Temperature", Sensor, Some("temperature"), Some("°C"), json!({}), json!(19.6), json!({})),
        s("Bedroom", "b_window", "Window", BinarySensor, Some("window"), None, json!({}), json!("on"), json!({})),
        s("Utility Room", "u_grid", "Grid Import", Sensor, Some("energy"), Some("kWh"), json!({}), json!(18342.6), json!({})),
        s("Utility Room", "u_export", "Grid Export", Sensor, Some("energy"), Some("kWh"), json!({}), json!(4121.3), json!({})),
        s("Utility Room", "u_solar", "Solar Production", Sensor, Some("energy"), Some("kWh"), json!({}), json!(9876.5), json!({})),
        s("Kitchen", "k_coffee_energy", "Coffee Machine Energy", Sensor, Some("energy"), Some("Wh"), json!({}), json!(51200), json!({})),
        s("Hallway", "h_phone", "Phone on Wi-Fi", BinarySensor, Some("presence"), None, json!({}), json!("on"), json!({})),
    ]
}

pub async fn setup(app: &Arc<App>) -> Result<()> {
    let specs = home();
    for sp in &specs {
        let device = DeviceSpec {
            unique_id: format!("dev_{}", sp.uid),
            name: format!("{} {}", sp.room, sp.name),
            manufacturer: Some("Hydrogen".into()),
            model: Some(format!("Virtual {}", sp.kind)),
            sw_version: Some(env!("CARGO_PKG_VERSION").into()),
            suggested_area: Some(sp.room.into()),
        };
        let entity = EntitySpec {
            unique_id: sp.uid.into(),
            kind: sp.kind,
            name: sp.name.into(),
            object_id: Some(format!("{}_{}", sp.room, sp.name)),
            device_unique_id: None,
            icon: None,
            device_class: sp.device_class.map(Into::into),
            unit: sp.unit.map(Into::into),
            capabilities: sp.caps.clone(),
        };
        announce(app, NAME, Announcement { device: Some(device), entities: vec![entity] }).await?;
        // Keep a restored state across restarts; only seed fresh entities.
        let id = app.registry.entity_by_unique(NAME, sp.uid).map(|e| e.id).unwrap_or_default();
        let current = app.states.get(&id);
        if current.is_none() || current.is_some_and(|s| s.value == json!(crate::model::UNAVAILABLE)) {
            report_state(app, NAME, sp.uid, StateReport { value: sp.value.clone(), attributes: sp.attrs.as_object().cloned(), replace: true })?;
        }
    }
    seed_energy(app).await?;
    let mut rx = app.hub.register(NAME);
    let a = app.clone();
    tokio::spawn(async move {
        while let Some((cmd, reply)) = rx.recv().await {
            let _ = reply.send(handle(&a, &cmd).map(|()| Value::Null));
        }
    });
    tokio::spawn(simulate(app.clone()));
    Ok(())
}

fn handle(app: &App, cmd: &Command) -> Result<(), String> {
    let e = app.registry.entity(&cmd.entity_id).ok_or("unknown entity")?;
    let cur = app.states.get(&e.id);
    let attr = |k: &str| cur.as_ref().and_then(|s| s.attributes.get(k).cloned());
    let d = cmd.data.as_object().cloned().unwrap_or_default();
    let mut a = Map::new();
    let value = match (e.kind, cmd.service.as_str()) {
        (_, "turn_off") => json!("off"),
        (EntityKind::Light, "turn_on") => {
            for k in ["brightness", "color_temp_k", "hs"] {
                if let Some(v) = d.get(k) {
                    a.insert(k.into(), v.clone());
                }
            }
            if d.contains_key("hs") {
                a.insert("color_mode".into(), json!("hs"));
            } else if d.contains_key("color_temp_k") {
                a.insert("color_mode".into(), json!("color_temp"));
            }
            json!("on")
        }
        (EntityKind::Switch, "turn_on") => {
            if e.unique_id == "k_coffee" {
                a.insert("power_w".into(), json!(1350));
            }
            json!("on")
        }
        (EntityKind::Climate, "turn_on") => json!("heat"),
        (EntityKind::Climate, "set_mode") => d.get("mode").cloned().unwrap_or(json!("heat")),
        (EntityKind::Climate, "set_temperature") => {
            a.insert("temperature".into(), d.get("temperature").cloned().unwrap_or(Value::Null));
            cur.as_ref().map(|s| s.value.clone()).unwrap_or(json!("heat"))
        }
        (EntityKind::Cover, "open") => {
            a.insert("position".into(), json!(100));
            json!("open")
        }
        (EntityKind::Cover, "close") => {
            a.insert("position".into(), json!(0));
            json!("closed")
        }
        (EntityKind::Cover, "set_position") => {
            let p = d.get("position").and_then(Value::as_i64).unwrap_or(0);
            a.insert("position".into(), json!(p));
            json!(if p == 0 { "closed" } else { "open" })
        }
        (EntityKind::Cover, "stop") => json!("stopped"),
        (EntityKind::Lock, "lock") => json!("locked"),
        (EntityKind::Lock, "unlock") => json!("unlocked"),
        (EntityKind::Lock, "open") => json!("open"),
        (EntityKind::MediaPlayer, "turn_on" | "play") => json!(if cmd.service == "play" { "playing" } else { "on" }),
        (EntityKind::MediaPlayer, "pause") => json!("paused"),
        (EntityKind::MediaPlayer, "stop") => json!("idle"),
        (EntityKind::MediaPlayer, "set_volume") => {
            a.insert("volume".into(), d.get("volume").cloned().unwrap_or(json!(0.3)));
            cur.as_ref().map(|s| s.value.clone()).unwrap_or(json!("on"))
        }
        (EntityKind::MediaPlayer, "mute") => {
            let muted = !attr("muted").and_then(|v| v.as_bool()).unwrap_or(false);
            a.insert("muted".into(), json!(muted));
            cur.as_ref().map(|s| s.value.clone()).unwrap_or(json!("on"))
        }
        (EntityKind::MediaPlayer, "select_source") => {
            a.insert("source".into(), d.get("source").cloned().unwrap_or(Value::Null));
            cur.as_ref().map(|s| s.value.clone()).unwrap_or(json!("on"))
        }
        (_, s) => return Err(format!("demo does not implement {s}")),
    };
    if e.kind == EntityKind::Switch && value == json!("off") {
        a.insert("power_w".into(), json!(0));
    }
    report_state(app, NAME, &e.unique_id, StateReport { value, attributes: Some(a), replace: false }).map_err(|e| e.to_string())
}

/// Point the energy dashboard at the demo meters and give them a week of readings,
/// the first time the demo home is created.
async fn seed_energy(app: &App) -> Result<()> {
    if crate::db::kv_get(&app.db, "energy.config").await?.is_some() {
        return Ok(());
    }
    let cfg = crate::energy::EnergyConfig {
        grid_import: vec!["sensor.utility_room_grid_import".into()],
        grid_export: vec!["sensor.utility_room_grid_export".into()],
        solar: vec!["sensor.utility_room_solar_production".into()],
        devices: vec!["sensor.kitchen_coffee_machine_energy".into()],
        price: Some(0.32),
        export_price: Some(0.08),
        currency: Some("EUR".into()),
        ..Default::default()
    };
    if cfg.grid_import.iter().chain(&cfg.devices).any(|id| app.registry.entity(id).is_none()) {
        return Ok(());
    }
    crate::db::kv_set_json(&app.db, "energy.config", &cfg).await?;
    // Hourly readings for the past 7 days, ending at the current values.
    let now = crate::util::now_ms() / crate::history::B1H * crate::history::B1H;
    let hours = 7 * 24;
    let mut tx = app.db.begin().await?;
    for (id, per_hour) in [
        ("sensor.utility_room_grid_import", [0.25, 0.2, 0.18, 0.18, 0.2, 0.3, 0.6, 0.8, 0.5, 0.2, 0.1, 0.05, 0.05, 0.08, 0.1, 0.2, 0.4, 0.9, 1.1, 1.0, 0.8, 0.6, 0.4, 0.3]),
        ("sensor.utility_room_grid_export", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 0.4, 0.9, 1.3, 1.5, 1.2, 0.8, 0.3, 0.05, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        ("sensor.utility_room_solar_production", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.05, 0.3, 0.8, 1.4, 2.0, 2.4, 2.6, 2.3, 1.8, 1.1, 0.5, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        ("sensor.kitchen_coffee_machine_energy", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 30.0, 60.0, 20.0, 0.0, 0.0, 0.0, 15.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ] {
        let Some(cur) = app.states.get(id).and_then(|s| s.value.as_f64()) else { continue };
        sqlx::query("INSERT OR IGNORE INTO history_keys (entity_id) VALUES (?)").bind(id).execute(&mut *tx).await?;
        let eid: i64 = sqlx::query_scalar("SELECT id FROM history_keys WHERE entity_id = ?").bind(id).fetch_one(&mut *tx).await?;
        let usage = |ts: i64| per_hour[chrono::Local.timestamp_millis_opt(ts).single().map_or(0, |t| chrono::Timelike::hour(&t)) as usize];
        let total: f64 = (1..=hours).map(|h| usage(now - h * crate::history::B1H)).sum();
        let mut v = cur - total;
        for h in (1..=hours).rev() {
            let ts = now - h * crate::history::B1H;
            v += usage(ts);
            sqlx::query("INSERT OR IGNORE INTO history_raw (eid, ts, num) VALUES (?, ?, ?)").bind(eid).bind(ts).bind((v * 1000.0).round() / 1000.0).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Gentle random walk on sensors so graphs have something to show.
async fn simulate(app: Arc<App>) {
    let mut tick = tokio::time::interval(Duration::from_secs(30));
    tick.tick().await; // the first tick is immediate
    let mut seed: u64 = crate::util::now_ms() as u64 | 1;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 1000) as f64 / 1000.0
    };
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            _ = app.shutdown.cancelled() => return,
        }
        for uid in ["lr_temp", "k_temp", "b_temp", "lr_hum"] {
            let Some(e) = app.registry.entity_by_unique(NAME, uid) else { continue };
            let Some(cur) = app.states.get(&e.id).and_then(|s| s.value.as_f64()) else { continue };
            let next = ((cur + (rnd() - 0.5) * 0.3) * 10.0).round() / 10.0;
            let _ = report_state(&app, NAME, uid, StateReport { value: json!(next), attributes: None, replace: false });
        }
        // Meters count up: a base load from the grid, solar by day, some of it sold.
        let hour = chrono::Timelike::hour(&chrono::Local::now());
        let sun = if (8..18).contains(&hour) { 0.02 + rnd() * 0.02 } else { 0.0 };
        let load = 0.004 + rnd() * 0.006 + app.states.get("switch.kitchen_coffee_machine").map_or(0.0, |s| if s.value == json!("on") { 0.011 } else { 0.0 });
        let bump = |uid: &str, by: f64| {
            let Some(e) = app.registry.entity_by_unique(NAME, uid) else { return };
            let Some(cur) = app.states.get(&e.id).and_then(|s| s.value.as_f64()) else { return };
            let _ = report_state(&app, NAME, uid, StateReport { value: json!(((cur + by) * 1000.0).round() / 1000.0), attributes: None, replace: false });
        };
        bump("u_solar", sun);
        bump("u_grid", (load - sun).max(0.0));
        bump("u_export", (sun - load).max(0.0));
        if app.states.get("switch.kitchen_coffee_machine").is_some_and(|s| s.value == json!("on")) {
            bump("k_coffee_energy", 11.0);
        }
        if rnd() < 0.15 {
            let on = rnd() < 0.5;
            let _ = report_state(&app, NAME, "h_motion", StateReport { value: json!(on), attributes: None, replace: false });
        }
    }
}
