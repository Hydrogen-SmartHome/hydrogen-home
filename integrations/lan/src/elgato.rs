//! Elgato Key Light, Ring Light and Light Strip (port 9123, `/elgato/lights`).

use std::net::SocketAddr;

use anyhow::{anyhow, bail, Result};
use hydrogen_sdk::{Device, EntityInfo, Kind};
use serde_json::{json, Map, Value};

use crate::http;
use crate::{brightness_from_pct, pct_from_brightness, Driver, Found, Update};

pub const PORT: u16 = 9123;

// The lights take colour temperature in mireds between these bounds (7000 K .. 2900 K).
const MIRED_MIN: f64 = 143.0;
const MIRED_MAX: f64 = 344.0;

pub async fn probe(addr: SocketAddr) -> Result<Found> {
    let info = http::get(addr, "/elgato/accessory-info").await?;
    let lights = http::get(addr, "/elgato/lights").await?;
    found(&info, &lights).ok_or_else(|| anyhow!("not an Elgato light"))
}

fn found(info: &Value, lights: &Value) -> Option<Found> {
    let s = |k: &str| info.get(k).and_then(Value::as_str).filter(|v| !v.is_empty());
    let id = s("serialNumber").or(s("macAddress"))?.to_ascii_lowercase().replace(':', "");
    let product = s("productName").unwrap_or("Elgato Light");
    let name = s("displayName").unwrap_or(product);
    let first = lights.pointer("/lights/0")?;
    let mut caps = json!({"brightness": true});
    if first.get("hue").is_some() {
        caps["color"] = json!("hs");
    } else if first.get("temperature").is_some() {
        caps["color_temp_k"] = json!([kelvin(MIRED_MAX), kelvin(MIRED_MIN)]);
    }
    let mut device = Device::new(format!("elgato-{id}"), name).manufacturer("Elgato").model(product);
    if let Some(v) = s("firmwareVersion") {
        device = device.sw_version(v);
    }
    Some(Found { device, entities: vec![EntityInfo::new("light", Kind::Light, name).capabilities(caps)], driver: Driver::Elgato })
}

fn kelvin(mired: f64) -> i64 {
    (1_000_000.0 / mired / 10.0).round() as i64 * 10
}

pub fn updates(lights: &Value) -> Vec<Update> {
    let Some(l) = lights.pointer("/lights/0") else { return Vec::new() };
    let on = l.get("on").and_then(Value::as_i64).unwrap_or(0) == 1;
    let mut a = Map::new();
    if let Some(b) = l.get("brightness").and_then(Value::as_f64) {
        a.insert("brightness".into(), json!(brightness_from_pct(b)));
    }
    if let (Some(h), Some(s)) = (l.get("hue").and_then(Value::as_f64), l.get("saturation").and_then(Value::as_f64)) {
        a.insert("hs".into(), json!([h, s]));
        a.insert("color_mode".into(), json!("hs"));
    } else if let Some(m) = l.get("temperature").and_then(Value::as_f64) {
        a.insert("color_temp_k".into(), json!(kelvin(m)));
        a.insert("color_mode".into(), json!("color_temp"));
    }
    vec![Update::new("light".into(), json!(if on { "on" } else { "off" }), a)]
}

pub async fn poll(addr: SocketAddr) -> Result<Vec<Update>> {
    Ok(updates(&http::get(addr, "/elgato/lights").await?))
}

pub fn body(service: &str, data: &Value) -> Value {
    let mut l = json!({"on": i32::from(service == "turn_on")});
    if service == "turn_on" {
        let num = |k: &str| data.get(k).and_then(Value::as_f64);
        if let Some(b) = num("brightness") {
            l["brightness"] = json!(pct_from_brightness(b));
        }
        if let Some(k) = num("color_temp_k") {
            l["temperature"] = json!((1_000_000.0 / k.max(1.0)).clamp(MIRED_MIN, MIRED_MAX).round() as i64);
        }
        if let Some([h, s]) = data.get("hs").and_then(Value::as_array).map(Vec::as_slice) {
            l["hue"] = json!(h.as_f64().unwrap_or(0.0));
            l["saturation"] = json!(s.as_f64().unwrap_or(0.0));
        }
    }
    json!({"numberOfLights": 1, "lights": [l]})
}

pub async fn command(addr: SocketAddr, service: &str, data: &Value) -> Result<()> {
    if !matches!(service, "turn_on" | "turn_off") {
        bail!("{service} is not supported on a light");
    }
    http::put(addr, "/elgato/lights", &body(service, data)).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_light() {
        let info = json!({"productName": "Elgato Key Light", "serialNumber": "BW33J1A02345", "displayName": "", "firmwareVersion": "1.0.3"});
        let lights = json!({"numberOfLights": 1, "lights": [{"on": 1, "brightness": 50, "temperature": 200}]});
        let f = found(&info, &lights).unwrap();
        assert_eq!(f.device.unique_id, "elgato-bw33j1a02345");
        assert_eq!(f.entities[0].name, "Elgato Key Light");
        assert_eq!(f.entities[0].capabilities["color_temp_k"], json!([2910, 6990]));
        let u = updates(&lights);
        assert_eq!(u[0].state, json!("on"));
        assert_eq!(u[0].attrs["brightness"], json!(128));
        assert_eq!(u[0].attrs["color_temp_k"], json!(5000));
        assert_eq!(body("turn_on", &json!({"brightness": 255, "color_temp_k": 2000})), json!({"numberOfLights": 1, "lights": [{"on": 1, "brightness": 100, "temperature": 344}]}));
    }
}
