//! WLED LED controllers, over their JSON API (`/json/info`, `/json/state`).

use std::net::SocketAddr;

use anyhow::{anyhow, Result};
use h2_mqtt_discovery::color;
use hydrogen_sdk::{Device, EntityInfo, Kind};
use serde_json::{json, Map, Value};

use crate::http;
use crate::{Driver, Found, Update};

pub async fn probe(addr: SocketAddr) -> Result<Found> {
    let info = http::get(addr, "/json/info").await?;
    found(&info).ok_or_else(|| anyhow!("not a WLED"))
}

fn found(info: &Value) -> Option<Found> {
    info.get("leds")?;
    let mac = info.get("mac")?.as_str()?.to_ascii_lowercase();
    let name = info.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or("WLED");
    let mut device = Device::new(format!("wled-{mac}"), name).manufacturer("WLED");
    if let Some(a) = info.get("arch").and_then(Value::as_str) {
        device = device.model(format!("WLED ({a})"));
    }
    if let Some(v) = info.get("ver").and_then(Value::as_str) {
        device = device.sw_version(v);
    }
    let light = EntityInfo::new("light", Kind::Light, name).capabilities(json!({"brightness": true, "color": "hs"}));
    Some(Found { device, entities: vec![light], driver: Driver::Wled })
}

pub fn updates(state: &Value) -> Vec<Update> {
    let on = state.get("on").and_then(Value::as_bool).unwrap_or(false);
    let mut a = Map::new();
    if let Some(b) = state.get("bri").and_then(Value::as_u64) {
        a.insert("brightness".into(), json!(b.min(255)));
    }
    let col = state.pointer("/seg/0/col/0").and_then(Value::as_array).filter(|c| c.len() >= 3);
    if let Some(c) = col {
        let c = |i: usize| c[i].as_u64().unwrap_or(0).min(255) as u8;
        let (h, s) = color::rgb_to_hs(c(0), c(1), c(2));
        a.insert("hs".into(), json!([h, s]));
        a.insert("color_mode".into(), json!("hs"));
    }
    vec![Update::new("light".into(), json!(if on { "on" } else { "off" }), a)]
}

pub async fn poll(addr: SocketAddr) -> Result<Vec<Update>> {
    Ok(updates(&http::get(addr, "/json/state").await?))
}

pub fn body(service: &str, data: &Value) -> Value {
    let mut b = json!({"on": service == "turn_on"});
    if let Some(t) = data.get("transition").and_then(Value::as_f64) {
        b["transition"] = json!((t * 10.0).clamp(0.0, 65535.0).round() as u64); // tenths of a second
    }
    if service == "turn_on" {
        if let Some(v) = data.get("brightness").and_then(Value::as_f64) {
            b["bri"] = json!(v.clamp(1.0, 255.0).round() as u64);
        }
        if let Some([h, s]) = data.get("hs").and_then(Value::as_array).map(Vec::as_slice) {
            let (r, g, bl) = color::hs_to_rgb(h.as_f64().unwrap_or(0.0), s.as_f64().unwrap_or(0.0));
            b["seg"] = json!([{"col": [[r, g, bl]]}]);
        }
    }
    b
}

pub async fn command(addr: SocketAddr, service: &str, data: &Value) -> Result<()> {
    if !matches!(service, "turn_on" | "turn_off") {
        anyhow::bail!("{service} is not supported on a light");
    }
    http::post(addr, "/json/state", &body(service, data)).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_state_and_commands() {
        let f = found(&json!({"ver": "0.14.4", "leds": {"count": 30}, "name": "Shelf", "mac": "AABBCCDDEEFF", "arch": "esp32"})).unwrap();
        assert_eq!(f.device.unique_id, "wled-aabbccddeeff");
        assert!(found(&json!({"name": "router"})).is_none());
        let u = updates(&json!({"on": true, "bri": 77, "seg": [{"col": [[255, 0, 0], [0, 0, 0]]}]}));
        assert_eq!(u[0].attrs["brightness"], json!(77));
        assert_eq!(u[0].attrs["hs"], json!([0.0, 100.0]));
        assert_eq!(body("turn_on", &json!({"brightness": 128, "hs": [240, 100], "transition": 1})), json!({"on": true, "transition": 10, "bri": 128, "seg": [{"col": [[0, 0, 255]]}]}));
        assert_eq!(body("turn_off", &json!({})), json!({"on": false}));
    }
}
