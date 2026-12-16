//! Shelly devices. Gen1 speaks a REST API (`/status`, `/relay/0?turn=on`); Gen2 and
//! later speak JSON-RPC on `/rpc`. Both answer `GET /shelly` without authentication.

use std::net::SocketAddr;

use anyhow::{anyhow, bail, Result};
use h2_mqtt_discovery::color;
use hydrogen_sdk::{Device, EntityInfo, Kind};
use serde_json::{json, Map, Value};

use crate::http;
use crate::{brightness_from_pct, pct_from_brightness, Driver, Found, Update};

/// Probe a host that may be a Shelly. Fails if it isn't one or needs a password.
pub async fn probe(addr: SocketAddr) -> Result<Found> {
    let info = http::get(addr, "/shelly").await?;
    let mac = info.get("mac").and_then(Value::as_str).ok_or_else(|| anyhow!("not a Shelly"))?.to_ascii_lowercase();
    let gen = info.get("gen").and_then(Value::as_u64).unwrap_or(1);
    if info.get("auth").and_then(Value::as_bool).unwrap_or(false) || info.get("auth_en").and_then(Value::as_bool).unwrap_or(false) {
        bail!("Shelly {mac} is password protected; turn off its restricted login to use it with Hydrogen");
    }
    let uid = format!("shelly-{mac}");
    if gen >= 2 {
        let config = rpc(addr, "Shelly.GetConfig", json!({})).await?;
        let status = rpc(addr, "Shelly.GetStatus", json!({})).await?;
        Ok(gen2_found(uid, &info, &config, &status))
    } else {
        let settings = http::get(addr, "/settings").await?;
        let status = http::get(addr, "/status").await?;
        Ok(gen1_found(uid, &info, &settings, &status))
    }
}

fn s<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    let mut v = v;
    for p in path {
        v = v.get(p)?;
    }
    v.as_str().filter(|s| !s.is_empty())
}

fn arr<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// "Kitchen" for a single channel, "Kitchen 2" for the second of several.
fn channel_name(base: &str, own: Option<&str>, i: usize, count: usize) -> String {
    match own {
        Some(n) => n.to_string(),
        None if count > 1 => format!("{base} {}", i + 1),
        None => base.to_string(),
    }
}

fn split_key(key: &str) -> Result<(&str, u64)> {
    let (kind, i) = key.rsplit_once('-').ok_or_else(|| anyhow!("bad channel {key}"))?;
    Ok((kind, i.parse()?))
}

fn power_sensor(key: String, name: String) -> EntityInfo {
    EntityInfo::new(key, Kind::Sensor, format!("{name} Power")).device_class("power").unit("W")
}

// ---------------------------------------------------------------- Gen1

#[derive(Debug, Clone)]
pub struct Gen1 {
    /// `light`, `color` or `white`: the endpoint that drives this device's lights.
    light_path: &'static str,
    bulb: bool,
}

fn gen1_found(uid: String, info: &Value, settings: &Value, status: &Value) -> Found {
    let ty = s(info, &["type"]).unwrap_or("Shelly");
    let mode = s(settings, &["mode"]).unwrap_or("");
    let name = s(settings, &["name"]).or(s(settings, &["device", "hostname"])).unwrap_or(ty).to_string();
    let mut entities = Vec::new();

    if mode != "roller" {
        let relays = arr(status, "relays");
        for i in 0..relays.len() {
            let own = arr(settings, "relays").get(i).and_then(|r| s(r, &["name"]));
            entities.push(EntityInfo::new(format!("relay-{i}"), Kind::Switch, channel_name(&name, own, i, relays.len())));
        }
    } else {
        let rollers = arr(status, "rollers");
        for (i, r) in rollers.iter().enumerate() {
            let own = arr(settings, "rollers").get(i).and_then(|r| s(r, &["name"]));
            let pos = r.get("positioning").and_then(Value::as_bool).unwrap_or(false);
            entities.push(
                EntityInfo::new(format!("roller-{i}"), Kind::Cover, channel_name(&name, own, i, rollers.len())).capabilities(json!({"position": pos})),
            );
        }
    }
    let lights = arr(status, "lights");
    for (i, l) in lights.iter().enumerate() {
        let own = arr(settings, "lights").get(i).and_then(|r| s(r, &["name"]));
        let mut caps = json!({"brightness": true});
        if mode == "color" && l.get("red").is_some() {
            caps["color"] = json!("hs");
        }
        if l.get("temp").is_some() {
            caps["color_temp_k"] = json!([2700, 6500]);
        }
        entities.push(EntityInfo::new(format!("light-{i}"), Kind::Light, channel_name(&name, own, i, lights.len())).capabilities(caps));
    }
    // The plain Shelly 1 reports a meter it doesn't have.
    if ty != "SHSW-1" {
        let meters = arr(status, "meters");
        for i in 0..meters.len() {
            entities.push(power_sensor(format!("power-{i}"), channel_name(&name, None, i, meters.len())));
        }
    }
    let emeters = arr(status, "emeters");
    for i in 0..emeters.len() {
        entities.push(power_sensor(format!("emeter-{i}"), channel_name(&name, None, i, emeters.len())));
    }

    let mut device = Device::new(uid, name).manufacturer("Shelly").model(ty);
    if let Some(fw) = s(info, &["fw"]) {
        device = device.sw_version(fw.rsplit('/').next().unwrap_or(fw));
    }
    let light_path = match (ty, mode) {
        ("SHRGBW2", "color") => "color",
        ("SHRGBW2", _) => "white",
        _ => "light",
    };
    Found { device, entities, driver: Driver::Shelly1(Gen1 { light_path, bulb: ty.starts_with("SHBLB") || ty.starts_with("SHCB") }) }
}

fn gen1_light_state(l: &Value) -> (Value, Map<String, Value>) {
    let on = l.get("ison").and_then(Value::as_bool).unwrap_or(false);
    let mut a = Map::new();
    let color = l.get("mode").and_then(Value::as_str) == Some("color");
    let pct = if color { l.get("gain") } else { l.get("brightness") }.and_then(Value::as_f64);
    if let Some(p) = pct {
        a.insert("brightness".into(), json!(brightness_from_pct(p)));
    }
    if color {
        let c = |k: &str| l.get(k).and_then(Value::as_u64).unwrap_or(0).min(255) as u8;
        let (h, s) = color::rgb_to_hs(c("red"), c("green"), c("blue"));
        a.insert("hs".into(), json!([h, s]));
        a.insert("color_mode".into(), json!("hs"));
    } else if let Some(t) = l.get("temp").and_then(Value::as_u64) {
        a.insert("color_temp_k".into(), json!(t));
        a.insert("color_mode".into(), json!("color_temp"));
    }
    (json!(if on { "on" } else { "off" }), a)
}

pub fn gen1_updates(status: &Value) -> Vec<Update> {
    let mut out = Vec::new();
    let power = |m: &Value| m.get("power").and_then(Value::as_f64).map(|p| (p * 10.0).round() / 10.0);
    for (i, r) in arr(status, "relays").iter().enumerate() {
        let on = r.get("ison").and_then(Value::as_bool).unwrap_or(false);
        let mut a = Map::new();
        if let Some(p) = arr(status, "meters").get(i).and_then(power) {
            a.insert("power_w".into(), json!(p));
        }
        out.push(Update::new(format!("relay-{i}"), json!(if on { "on" } else { "off" }), a));
    }
    for (i, r) in arr(status, "rollers").iter().enumerate() {
        let pos = r.get("current_pos").and_then(Value::as_i64);
        let state = match r.get("state").and_then(Value::as_str) {
            Some("open") => "opening",
            Some("close") => "closing",
            _ => match pos {
                Some(0) => "closed",
                Some(_) => "open",
                None => "stopped",
            },
        };
        let mut a = Map::new();
        if let Some(p) = pos.filter(|p| *p >= 0) {
            a.insert("position".into(), json!(p));
        }
        out.push(Update::new(format!("roller-{i}"), json!(state), a));
    }
    for (i, l) in arr(status, "lights").iter().enumerate() {
        let (st, a) = gen1_light_state(l);
        out.push(Update::new(format!("light-{i}"), st, a));
    }
    for (i, m) in arr(status, "meters").iter().enumerate() {
        if let Some(p) = power(m) {
            out.push(Update::new(format!("power-{i}"), json!(p), Map::new()));
        }
    }
    for (i, m) in arr(status, "emeters").iter().enumerate() {
        if let Some(p) = power(m) {
            out.push(Update::new(format!("emeter-{i}"), json!(p), Map::new()));
        }
    }
    out
}

pub async fn gen1_poll(addr: SocketAddr) -> Result<Vec<Update>> {
    Ok(gen1_updates(&http::get(addr, "/status").await?))
}

/// The request path for a Gen1 command.
pub fn gen1_path(d: &Gen1, key: &str, service: &str, data: &Value) -> Result<String> {
    let (kind, i) = split_key(key)?;
    let num = |k: &str| data.get(k).and_then(Value::as_f64);
    Ok(match (kind, service) {
        ("relay", "turn_on" | "turn_off") => format!("/relay/{i}?turn={}", if service == "turn_on" { "on" } else { "off" }),
        ("roller", "open") => format!("/roller/{i}?go=open"),
        ("roller", "close") => format!("/roller/{i}?go=close"),
        ("roller", "stop") => format!("/roller/{i}?go=stop"),
        ("roller", "set_position") => {
            let p = num("position").ok_or_else(|| anyhow!("position missing"))?.clamp(0.0, 100.0).round();
            format!("/roller/{i}?go=to_pos&roller_pos={p}")
        }
        ("light", "turn_on" | "turn_off") => {
            let mut q = vec![format!("turn={}", if service == "turn_on" { "on" } else { "off" })];
            if let Some(t) = num("transition") {
                q.push(format!("transition={}", (t * 1000.0).clamp(0.0, 5000.0).round()));
            }
            if service == "turn_on" {
                if let Some(b) = num("brightness") {
                    let key = if d.light_path == "color" { "gain" } else { "brightness" };
                    q.push(format!("{key}={}", pct_from_brightness(b)));
                }
                if let Some([h, s]) = data.get("hs").and_then(Value::as_array).and_then(|v| <&[Value; 2]>::try_from(v.as_slice()).ok()) {
                    let (r, g, b) = color::hs_to_rgb(h.as_f64().unwrap_or(0.0), s.as_f64().unwrap_or(0.0));
                    q.push(format!("red={r}&green={g}&blue={b}"));
                    if d.bulb {
                        q.push("mode=color".into());
                    }
                }
                if let Some(k) = num("color_temp_k") {
                    q.push(format!("temp={}", k.clamp(2700.0, 6500.0).round()));
                    if d.bulb {
                        q.push("mode=white".into());
                    }
                }
            }
            format!("/{}/{i}?{}", d.light_path, q.join("&"))
        }
        _ => bail!("{service} is not supported on {key}"),
    })
}

pub async fn gen1_command(d: &Gen1, addr: SocketAddr, key: &str, service: &str, data: &Value) -> Result<()> {
    http::get(addr, &gen1_path(d, key, service, data)?).await.map(drop)
}

// ---------------------------------------------------------------- Gen2+

async fn rpc(addr: SocketAddr, method: &str, params: Value) -> Result<Value> {
    let r = http::post(addr, "/rpc", &json!({"id": 1, "method": method, "params": params})).await?;
    if let Some(e) = r.get("error") {
        bail!("{method}: {}", e.get("message").and_then(Value::as_str).unwrap_or("failed"));
    }
    Ok(r.get("result").cloned().unwrap_or(r))
}

/// Component types we expose, with their RPC namespace.
const GEN2_KINDS: &[(&str, &str)] = &[("switch", "Switch"), ("light", "Light"), ("rgb", "RGB"), ("rgbw", "RGBW"), ("cct", "CCT"), ("cover", "Cover")];

fn gen2_components(status: &Value) -> Vec<(&str, u64, &Value)> {
    let mut v: Vec<_> = status
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| {
            let (kind, i) = k.split_once(':')?;
            Some((kind, i.parse().ok()?, v))
        })
        .collect();
    v.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    v
}

fn gen2_found(uid: String, info: &Value, config: &Value, status: &Value) -> Found {
    let name = s(config, &["sys", "device", "name"]).or(s(info, &["name"])).or(s(info, &["id"])).unwrap_or("Shelly").to_string();
    let comps = gen2_components(status);
    let count = |kind: &str| comps.iter().filter(|c| c.0 == kind).count();
    let mut entities = Vec::new();
    for &(kind, i, st) in &comps {
        let own = s(config, &[&format!("{kind}:{i}"), "name"]);
        let n = channel_name(&name, own, i as usize, count(kind));
        let key = format!("{kind}-{i}");
        match kind {
            "switch" => {
                entities.push(EntityInfo::new(key, Kind::Switch, n.clone()));
                if st.get("apower").is_some() {
                    entities.push(power_sensor(format!("power-{i}"), n));
                }
            }
            "light" => entities.push(EntityInfo::new(key, Kind::Light, n).capabilities(json!({"brightness": true}))),
            "rgb" | "rgbw" => entities.push(EntityInfo::new(key, Kind::Light, n).capabilities(json!({"brightness": true, "color": "hs"}))),
            "cct" => entities.push(EntityInfo::new(key, Kind::Light, n).capabilities(json!({"brightness": true, "color_temp_k": [2700, 6500]}))),
            "cover" => {
                let pos = st.get("pos_control").and_then(Value::as_bool).unwrap_or(false);
                entities.push(EntityInfo::new(key, Kind::Cover, n).capabilities(json!({"position": pos})));
            }
            "temperature" => entities.push(EntityInfo::new(key, Kind::Sensor, format!("{n} Temperature")).device_class("temperature").unit("°C")),
            "humidity" => entities.push(EntityInfo::new(key, Kind::Sensor, format!("{n} Humidity")).device_class("humidity").unit("%")),
            "pm1" | "em1" => entities.push(power_sensor(key, n)),
            _ => {}
        }
    }
    let mut device = Device::new(uid, name).manufacturer("Shelly");
    if let Some(m) = s(info, &["app"]).or(s(info, &["model"])) {
        device = device.model(m);
    }
    if let Some(v) = s(info, &["ver"]) {
        device = device.sw_version(v);
    }
    Found { device, entities, driver: Driver::Shelly2 }
}

pub fn gen2_updates(status: &Value) -> Vec<Update> {
    let mut out = Vec::new();
    let onoff = |v: &Value| json!(if v.get("output").and_then(Value::as_bool).unwrap_or(false) { "on" } else { "off" });
    let round1 = |v: f64| (v * 10.0).round() / 10.0;
    for (kind, i, st) in gen2_components(status) {
        let key = format!("{kind}-{i}");
        match kind {
            "switch" => {
                let mut a = Map::new();
                if let Some(p) = st.get("apower").and_then(Value::as_f64) {
                    a.insert("power_w".into(), json!(round1(p)));
                    out.push(Update::new(format!("power-{i}"), json!(round1(p)), Map::new()));
                }
                out.push(Update::new(key, onoff(st), a));
            }
            "light" | "rgb" | "rgbw" | "cct" => {
                let mut a = Map::new();
                if let Some(b) = st.get("brightness").and_then(Value::as_f64) {
                    a.insert("brightness".into(), json!(brightness_from_pct(b)));
                }
                if let Some(c) = st.get("rgb").and_then(Value::as_array).filter(|c| c.len() >= 3) {
                    let c = |i: usize| c[i].as_u64().unwrap_or(0).min(255) as u8;
                    let (h, s) = color::rgb_to_hs(c(0), c(1), c(2));
                    a.insert("hs".into(), json!([h, s]));
                    a.insert("color_mode".into(), json!("hs"));
                }
                if let Some(k) = st.get("ct").and_then(Value::as_u64) {
                    a.insert("color_temp_k".into(), json!(k));
                    a.insert("color_mode".into(), json!("color_temp"));
                }
                out.push(Update::new(key, onoff(st), a));
            }
            "cover" => {
                let mut a = Map::new();
                if let Some(p) = st.get("current_pos").and_then(Value::as_i64) {
                    a.insert("position".into(), json!(p));
                }
                let state = st
                    .get("state")
                    .and_then(Value::as_str)
                    .filter(|s| matches!(*s, "open" | "closed" | "opening" | "closing" | "stopped"))
                    .unwrap_or("stopped");
                out.push(Update::new(key, json!(state), a));
            }
            "temperature" => {
                if let Some(t) = st.get("tC").and_then(Value::as_f64) {
                    out.push(Update::new(key, json!(round1(t)), Map::new()));
                }
            }
            "humidity" => {
                if let Some(h) = st.get("rh").and_then(Value::as_f64) {
                    out.push(Update::new(key, json!(round1(h)), Map::new()));
                }
            }
            "pm1" | "em1" => {
                if let Some(p) = st.get("apower").or(st.get("act_power")).and_then(Value::as_f64) {
                    out.push(Update::new(key, json!(round1(p)), Map::new()));
                }
            }
            _ => {}
        }
    }
    out
}

pub async fn gen2_poll(addr: SocketAddr) -> Result<Vec<Update>> {
    Ok(gen2_updates(&rpc(addr, "Shelly.GetStatus", json!({})).await?))
}

/// The RPC method and params for a Gen2 command.
pub fn gen2_call(key: &str, service: &str, data: &Value) -> Result<(String, Value)> {
    let (kind, id) = split_key(key)?;
    let ns = GEN2_KINDS.iter().find(|k| k.0 == kind).map(|k| k.1).ok_or_else(|| anyhow!("{key} takes no commands"))?;
    let num = |k: &str| data.get(k).and_then(Value::as_f64);
    let mut p = json!({"id": id});
    let method = match (kind, service) {
        ("cover", "open") => "Open",
        ("cover", "close") => "Close",
        ("cover", "stop") => "Stop",
        ("cover", "set_position") => {
            p["pos"] = json!(num("position").ok_or_else(|| anyhow!("position missing"))?.clamp(0.0, 100.0).round() as i64);
            "GoToPosition"
        }
        ("cover", _) => bail!("{service} is not supported on a cover"),
        (_, "turn_on" | "turn_off") => {
            p["on"] = json!(service == "turn_on");
            if kind != "switch" {
                if let Some(t) = num("transition") {
                    p["transition_duration"] = json!(t.max(0.0));
                }
            }
            if service == "turn_on" && kind != "switch" {
                if let Some(b) = num("brightness") {
                    p["brightness"] = json!(pct_from_brightness(b));
                }
                if let (Some([h, s]), true) = (data.get("hs").and_then(Value::as_array).map(Vec::as_slice), kind.starts_with("rgb")) {
                    let (r, g, b) = color::hs_to_rgb(h.as_f64().unwrap_or(0.0), s.as_f64().unwrap_or(0.0));
                    p["rgb"] = json!([r, g, b]);
                }
                if let (Some(k), "cct") = (num("color_temp_k"), kind) {
                    p["ct"] = json!(k.round() as i64);
                }
            }
            "Set"
        }
        _ => bail!("{service} is not supported on {key}"),
    };
    Ok((format!("{ns}.{method}"), p))
}

pub async fn gen2_command(addr: SocketAddr, key: &str, service: &str, data: &Value) -> Result<()> {
    let (method, params) = gen2_call(key, service, data)?;
    rpc(addr, &method, params).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(f: &Found) -> Vec<(&str, &str)> {
        f.entities.iter().map(|e| (e.unique_id.as_str(), e.name.as_str())).collect()
    }

    #[test]
    fn gen1_switch25_relay_mode() {
        let info = json!({"type": "SHSW-25", "mac": "A4CF12F45A3B", "auth": false, "fw": "20230913-112003/v1.14.0-gcb84623"});
        let settings = json!({"mode": "relay", "name": "Kitchen", "relays": [{"name": "Ceiling"}, {"name": null}]});
        let status = json!({"relays": [{"ison": true}, {"ison": false}], "meters": [{"power": 12.34}, {"power": 0}]});
        let f = gen1_found("shelly-a4cf12f45a3b".into(), &info, &settings, &status);
        assert_eq!(f.device.sw_version.as_deref(), Some("v1.14.0-gcb84623"));
        assert_eq!(keys(&f), [("relay-0", "Ceiling"), ("relay-1", "Kitchen 2"), ("power-0", "Kitchen 1 Power"), ("power-1", "Kitchen 2 Power")]);
        let u = gen1_updates(&status);
        assert_eq!(u[0].state, json!("on"));
        assert_eq!(u[0].attrs["power_w"], json!(12.3));
    }

    #[test]
    fn gen1_roller_and_dimmer_paths() {
        let d = Gen1 { light_path: "light", bulb: false };
        assert_eq!(gen1_path(&d, "roller-0", "set_position", &json!({"position": 42.4})).unwrap(), "/roller/0?go=to_pos&roller_pos=42");
        assert_eq!(gen1_path(&d, "light-0", "turn_on", &json!({"brightness": 255, "transition": 0.5})).unwrap(), "/light/0?turn=on&transition=500&brightness=100");
        let rgbw = Gen1 { light_path: "color", bulb: false };
        assert_eq!(gen1_path(&rgbw, "light-0", "turn_on", &json!({"hs": [0, 100]})).unwrap(), "/color/0?turn=on&red=255&green=0&blue=0");
        assert!(gen1_path(&d, "relay-0", "open", &json!({})).is_err());
    }

    #[test]
    fn gen2_plus2pm_and_rgbw() {
        let info = json!({"id": "shellyplus2pm-aa", "mac": "AA", "gen": 2, "app": "Plus2PM", "ver": "1.4.4"});
        let config = json!({"sys": {"device": {"name": "Hall"}}, "switch:0": {"name": "Spots"}, "switch:1": {"name": null}});
        let status = json!({"switch:1": {"output": false, "apower": 0}, "switch:0": {"output": true, "apower": 5.55}, "input:0": {}, "temperature:0": {"tC": 21.04}});
        let f = gen2_found("shelly-aa".into(), &info, &config, &status);
        assert_eq!(keys(&f), [("switch-0", "Spots"), ("power-0", "Spots Power"), ("switch-1", "Hall 2"), ("power-1", "Hall 2 Power"), ("temperature-0", "Hall Temperature")]);
        let u = gen2_updates(&status);
        assert!(u.iter().any(|u| u.key == "switch-0" && u.state == json!("on") && u.attrs["power_w"] == json!(5.6)));
        assert!(u.iter().any(|u| u.key == "temperature-0" && u.state == json!(21.0)));

        let (m, p) = gen2_call("rgbw-0", "turn_on", &json!({"brightness": 128, "hs": [120, 100]})).unwrap();
        assert_eq!(m, "RGBW.Set");
        assert_eq!(p, json!({"id": 0, "on": true, "brightness": 50, "rgb": [0, 255, 0]}));
        assert_eq!(gen2_call("cover-1", "set_position", &json!({"position": 30})).unwrap(), ("Cover.GoToPosition".into(), json!({"id": 1, "pos": 30})));
        assert!(gen2_call("temperature-0", "turn_on", &json!({})).is_err());
    }
}
