//! In-process demo integration: a small virtual home for trying the UI and
//! for benchmarks. Enabled with `--demo`.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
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
    let mut rx = app.hub.register(NAME);
    let a = app.clone();
    tokio::spawn(async move {
        while let Some((cmd, reply)) = rx.recv().await {
            let _ = reply.send(handle(&a, &cmd));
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
        if rnd() < 0.15 {
            let on = rnd() < 0.5;
            let _ = report_state(&app, NAME, "h_motion", StateReport { value: json!(on), attributes: None, replace: false });
        }
    }
}
