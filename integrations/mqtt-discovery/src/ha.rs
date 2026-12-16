//! Translation between MQTT discovery configs (the format Zigbee2MQTT, Tasmota and
//! ESPHome publish under `homeassistant/`) and Hydrogen entities.

use std::collections::HashMap;

use hydrogen_sdk::{Device, EntityInfo, Kind};
use serde_json::{json, Map, Value};

use crate::color;
use crate::template::{as_f64, as_string, Template};

/// Abbreviations used in discovery payloads, expanded before use.
const ABBREVIATIONS: &[(&str, &str)] = &[
    ("act_t", "action_topic"),
    ("act_tpl", "action_template"),
    ("avty", "availability"),
    ("avty_mode", "availability_mode"),
    ("avty_t", "availability_topic"),
    ("avty_tpl", "availability_template"),
    ("bri_cmd_t", "brightness_command_topic"),
    ("bri_scl", "brightness_scale"),
    ("bri_stat_t", "brightness_state_topic"),
    ("bri_val_tpl", "brightness_value_template"),
    ("clr_temp_cmd_t", "color_temp_command_topic"),
    ("clr_temp_stat_t", "color_temp_state_topic"),
    ("clr_temp_val_tpl", "color_temp_value_template"),
    ("clrm", "color_mode"),
    ("cmd_t", "command_topic"),
    ("curr_temp_t", "current_temperature_topic"),
    ("curr_temp_tpl", "current_temperature_template"),
    ("dev", "device"),
    ("dev_cla", "device_class"),
    ("fx_list", "effect_list"),
    ("ic", "icon"),
    ("json_attr_t", "json_attributes_topic"),
    ("json_attr_tpl", "json_attributes_template"),
    ("max_mirs", "max_mireds"),
    ("min_mirs", "min_mireds"),
    ("max_temp", "max_temp"),
    ("min_temp", "min_temp"),
    ("mode_cmd_t", "mode_command_topic"),
    ("mode_stat_t", "mode_state_topic"),
    ("mode_stat_tpl", "mode_state_template"),
    ("obj_id", "object_id"),
    ("opt", "optimistic"),
    ("pl_avail", "payload_available"),
    ("pl_cls", "payload_close"),
    ("pl_lock", "payload_lock"),
    ("pl_not_avail", "payload_not_available"),
    ("pl_off", "payload_off"),
    ("pl_on", "payload_on"),
    ("pl_open", "payload_open"),
    ("pl_stop", "payload_stop"),
    ("pl_unlk", "payload_unlock"),
    ("pos_clsd", "position_closed"),
    ("pos_open", "position_open"),
    ("pos_t", "position_topic"),
    ("pos_tpl", "position_template"),
    ("rgb_cmd_t", "rgb_command_topic"),
    ("rgb_stat_t", "rgb_state_topic"),
    ("rgb_val_tpl", "rgb_value_template"),
    ("schema", "schema"),
    ("set_pos_t", "set_position_topic"),
    ("stat_cla", "state_class"),
    ("stat_clsd", "state_closed"),
    ("stat_closing", "state_closing"),
    ("stat_locked", "state_locked"),
    ("stat_locking", "state_locking"),
    ("stat_off", "state_off"),
    ("stat_on", "state_on"),
    ("stat_open", "state_open"),
    ("stat_opening", "state_opening"),
    ("stat_stopped", "state_stopped"),
    ("stat_t", "state_topic"),
    ("stat_tpl", "state_template"),
    ("stat_unlocked", "state_unlocked"),
    ("stat_unlocking", "state_unlocking"),
    ("stat_val_tpl", "state_value_template"),
    ("sup_clrm", "supported_color_modes"),
    ("temp_cmd_t", "temperature_command_topic"),
    ("temp_stat_t", "temperature_state_topic"),
    ("temp_stat_tpl", "temperature_state_template"),
    ("temp_step", "temp_step"),
    ("uniq_id", "unique_id"),
    ("unit_of_meas", "unit_of_measurement"),
    ("val_tpl", "value_template"),
];

const DEVICE_ABBREVIATIONS: &[(&str, &str)] = &[
    ("ids", "identifiers"),
    ("mf", "manufacturer"),
    ("mdl", "model"),
    ("sw", "sw_version"),
    ("sa", "suggested_area"),
    ("cns", "connections"),
];

const AVAILABILITY_ABBREVIATIONS: &[(&str, &str)] =
    &[("t", "topic"), ("pl_avail", "payload_available"), ("pl_not_avail", "payload_not_available"), ("val_tpl", "value_template")];

fn expand_keys(m: Map<String, Value>, table: &[(&str, &str)]) -> Map<String, Value> {
    m.into_iter()
        .map(|(k, v)| {
            let k = table.iter().find(|(a, _)| *a == k).map(|(_, full)| full.to_string()).unwrap_or(k);
            (k, v)
        })
        .collect()
}

/// Expand abbreviations and substitute the `~` base topic.
pub fn expand(raw: Map<String, Value>) -> Map<String, Value> {
    let base = raw.get("~").and_then(Value::as_str).map(str::to_string);
    let mut m = expand_keys(raw, ABBREVIATIONS);
    if let Some(Value::Object(d)) = m.remove("device") {
        m.insert("device".into(), Value::Object(expand_keys(d, DEVICE_ABBREVIATIONS)));
    }
    if let Some(Value::Array(list)) = m.remove("availability") {
        let list = list
            .into_iter()
            .map(|v| match v {
                Value::Object(o) => Value::Object(expand_keys(o, AVAILABILITY_ABBREVIATIONS)),
                other => other,
            })
            .collect();
        m.insert("availability".into(), Value::Array(list));
    }
    if let Some(base) = base {
        let sub = |s: &str| {
            if let Some(r) = s.strip_prefix('~') {
                format!("{base}{r}")
            } else if let Some(l) = s.strip_suffix('~') {
                format!("{l}{base}")
            } else {
                s.to_string()
            }
        };
        for (k, v) in m.iter_mut() {
            if k.ends_with("topic") {
                if let Value::String(s) = v {
                    *s = sub(s);
                }
            }
        }
        if let Some(Value::Array(list)) = m.get_mut("availability") {
            for item in list {
                if let Some(Value::String(s)) = item.get_mut("topic") {
                    *s = sub(s);
                }
            }
        }
    }
    m
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    State,
    Brightness,
    ColorTemp,
    Rgb,
    Position,
    Mode,
    TargetTemp,
    CurrentTemp,
    Action,
    Attributes,
    Availability(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    Light,
    Switch,
    Sensor,
    BinarySensor,
    Cover,
    Lock,
    Climate,
}

impl Component {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "light" => Self::Light,
            "switch" => Self::Switch,
            "sensor" => Self::Sensor,
            "binary_sensor" => Self::BinarySensor,
            "cover" => Self::Cover,
            "lock" => Self::Lock,
            "climate" => Self::Climate,
            _ => return None,
        })
    }

    fn kind(self) -> Kind {
        match self {
            Self::Light => Kind::Light,
            Self::Switch => Kind::Switch,
            Self::Sensor => Kind::Sensor,
            Self::BinarySensor => Kind::BinarySensor,
            Self::Cover => Kind::Cover,
            Self::Lock => Kind::Lock,
            Self::Climate => Kind::Climate,
        }
    }
}

/// The runtime view of one entity, from which Hydrogen states are reported.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntityState {
    pub value: Option<Value>,
    pub attrs: Map<String, Value>,
    pub availability: HashMap<usize, bool>,
    /// Result of the most recent availability message.
    pub last_available: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct Mapped {
    pub uid: String,
    pub component: Component,
    pub device: Option<Device>,
    /// Key grouping entities of the same physical device.
    pub device_key: String,
    pub info: EntityInfo,
    cfg: Map<String, Value>,
    templates: HashMap<&'static str, Template>,
    json_schema: bool,
    pub optimistic: bool,
}

pub fn sanitize_uid(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' { c } else { '_' }).collect()
}

const TEMPLATE_KEYS: &[&str] = &[
    "value_template",
    "state_value_template",
    "brightness_value_template",
    "color_temp_value_template",
    "rgb_value_template",
    "position_template",
    "mode_state_template",
    "temperature_state_template",
    "current_temperature_template",
    "action_template",
    "json_attributes_template",
    "availability_template",
];

impl Mapped {
    /// Build from a discovery message on `<prefix>/<component>/[<node>/]<object>/config`.
    pub fn from_config(component: &str, node: Option<&str>, object: &str, payload: &[u8]) -> Result<Self, String> {
        let component = Component::parse(component).ok_or_else(|| format!("unsupported component {component}"))?;
        let raw: Map<String, Value> = serde_json::from_slice(payload).map_err(|e| format!("bad config JSON: {e}"))?;
        let cfg = expand(raw);
        let s = |k: &str| cfg.get(k).and_then(Value::as_str).map(str::to_string);

        let uid = sanitize_uid(&s("unique_id").unwrap_or_else(|| match node {
            Some(n) => format!("{n}_{object}"),
            None => object.to_string(),
        }));

        let device = cfg.get("device").and_then(Value::as_object).map(|d| {
            let ids = match d.get("identifiers") {
                Some(Value::Array(a)) => a.first().map(as_string),
                Some(v) => Some(as_string(v)),
                None => None,
            }
            .or_else(|| match d.get("connections") {
                Some(Value::Array(a)) => a.first().and_then(|c| c.get(1)).map(as_string),
                _ => None,
            })
            .unwrap_or_else(|| uid.clone());
            let ds = |k: &str| d.get(k).map(as_string).filter(|v| !v.is_empty());
            Device {
                unique_id: sanitize_uid(&ids),
                name: ds("name").unwrap_or_else(|| ids.clone()),
                manufacturer: ds("manufacturer"),
                model: ds("model"),
                sw_version: ds("sw_version"),
                suggested_area: ds("suggested_area"),
            }
        });
        let device_key = device.as_ref().map(|d| d.unique_id.clone()).unwrap_or_else(|| format!("_{uid}"));

        // A null/missing entity name means "the device itself".
        let name = match (cfg.get("name"), &device) {
            (Some(Value::String(n)), _) if !n.is_empty() => n.clone(),
            (_, Some(d)) => d.name.clone(),
            _ => object.to_string(),
        };

        let mut templates = HashMap::new();
        for &k in TEMPLATE_KEYS {
            if let Some(src) = cfg.get(k).and_then(Value::as_str) {
                match Template::parse(src) {
                    Ok(t) => {
                        templates.insert(k, t);
                    }
                    Err(e) => tracing::warn!(entity = uid, "{e}; using raw payload"),
                }
            }
        }

        let json_schema = cfg.get("schema").and_then(Value::as_str) == Some("json");
        let optimistic = cfg.get("optimistic").and_then(Value::as_bool).unwrap_or(false)
            || (!cfg.contains_key("state_topic") && cfg.contains_key("command_topic") && !matches!(component, Component::Cover) )
            || (component == Component::Cover && !cfg.contains_key("state_topic") && !cfg.contains_key("position_topic"));

        let mut info = EntityInfo::new(uid.clone(), component.kind(), name.clone());
        info.object_id = s("object_id").or_else(|| device.as_ref().map(|d| {
            if name.starts_with(&d.name) { name.clone() } else { format!("{} {}", d.name, name) }
        }));
        info.device_class = s("device_class");
        info.unit = s("unit_of_measurement");
        info.icon = s("icon").map(|i| i.trim_start_matches("mdi:").to_string());

        let mut m = Mapped { uid, component, device, device_key, info, cfg, templates, json_schema, optimistic };
        m.info.capabilities = m.capabilities();
        Ok(m)
    }

    fn str(&self, k: &str) -> Option<&str> {
        self.cfg.get(k).and_then(Value::as_str)
    }

    fn str_or<'a>(&'a self, k: &str, default: &'a str) -> String {
        self.cfg.get(k).map(as_string).unwrap_or_else(|| default.to_string())
    }

    fn f64_or(&self, k: &str, default: f64) -> f64 {
        self.cfg.get(k).and_then(as_f64).unwrap_or(default)
    }

    fn color_modes(&self) -> Vec<String> {
        let mut modes: Vec<String> = self
            .cfg
            .get("supported_color_modes")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        // Legacy JSON-schema flags.
        for (flag, mode) in [("color_temp", "color_temp"), ("hs", "hs"), ("xy", "xy"), ("rgb", "rgb")] {
            if self.cfg.get(flag).and_then(Value::as_bool) == Some(true) && !modes.iter().any(|m| m == mode) {
                modes.push(mode.into());
            }
        }
        if !self.json_schema {
            if self.cfg.contains_key("color_temp_command_topic") {
                modes.push("color_temp".into());
            }
            if self.cfg.contains_key("rgb_command_topic") {
                modes.push("rgb".into());
            }
            if self.cfg.contains_key("brightness_command_topic") && modes.is_empty() {
                modes.push("brightness".into());
            }
        }
        modes
    }

    fn capabilities(&self) -> Value {
        match self.component {
            Component::Light => {
                let modes = self.color_modes();
                let color = modes.iter().any(|m| matches!(m.as_str(), "hs" | "xy" | "rgb" | "rgbw" | "rgbww"));
                let ct = modes.iter().any(|m| m == "color_temp");
                let brightness = self.cfg.get("brightness").and_then(Value::as_bool).unwrap_or(false)
                    || modes.iter().any(|m| m != "onoff")
                    || self.cfg.contains_key("brightness_command_topic");
                let mut c = json!({"brightness": brightness});
                if ct {
                    let (min_m, max_m) = (self.f64_or("min_mireds", 153.0), self.f64_or("max_mireds", 500.0));
                    c["color_temp_k"] = json!([color::mired_to_kelvin(max_m), color::mired_to_kelvin(min_m)]);
                }
                if color {
                    c["color"] = json!("hs");
                }
                c
            }
            Component::Cover => json!({"position": self.cfg.contains_key("set_position_topic")}),
            Component::Climate => {
                let modes = self.cfg.get("modes").cloned().unwrap_or(json!(["off", "heat"]));
                json!({
                    "modes": modes,
                    "min_temp": self.f64_or("min_temp", 7.0),
                    "max_temp": self.f64_or("max_temp", 35.0),
                    "step": self.f64_or("temp_step", self.f64_or("precision", 0.5)),
                })
            }
            Component::Lock => json!({"open": self.cfg.contains_key("payload_open")}),
            _ => json!({}),
        }
    }

    /// Topics this entity listens to.
    pub fn subscriptions(&self) -> Vec<(String, Role)> {
        let mut out = Vec::new();
        let mut add = |k: &str, r: Role| {
            if let Some(t) = self.str(k) {
                out.push((t.to_string(), r));
            }
        };
        add("state_topic", Role::State);
        add("brightness_state_topic", Role::Brightness);
        add("color_temp_state_topic", Role::ColorTemp);
        add("rgb_state_topic", Role::Rgb);
        add("position_topic", Role::Position);
        add("mode_state_topic", Role::Mode);
        add("temperature_state_topic", Role::TargetTemp);
        add("current_temperature_topic", Role::CurrentTemp);
        add("action_topic", Role::Action);
        add("json_attributes_topic", Role::Attributes);
        add("availability_topic", Role::Availability(0));
        if let Some(list) = self.cfg.get("availability").and_then(Value::as_array) {
            for (i, a) in list.iter().enumerate() {
                if let Some(t) = a.get("topic").and_then(Value::as_str) {
                    out.push((t.to_string(), Role::Availability(i + 1)));
                }
            }
        }
        out
    }

    fn render(&self, key: &'static str, payload: &str) -> Option<Value> {
        match self.templates.get(key) {
            Some(t) => t.render(payload),
            None => Some(Value::String(payload.to_string())),
        }
    }

    fn render_any(&self, keys: &[&'static str], payload: &str) -> Option<Value> {
        for k in keys {
            if let Some(t) = self.templates.get(k) {
                return t.render(payload);
            }
        }
        Some(Value::String(payload.to_string()))
    }

    /// Whether the entity is available, given its availability topics.
    pub fn available(&self, st: &EntityState) -> bool {
        if st.availability.is_empty() {
            return true;
        }
        match self.str("availability_mode").unwrap_or("latest") {
            "all" => st.availability.values().all(|v| *v),
            "any" => st.availability.values().any(|v| *v),
            _ => st.last_available.unwrap_or(true),
        }
    }

    /// The value to report to Hydrogen.
    pub fn report(&self, st: &EntityState) -> Value {
        if !self.available(st) {
            return json!("unavailable");
        }
        st.value.clone().unwrap_or(json!("unknown"))
    }

    /// Apply an incoming MQTT message. Returns true if the reported state changed.
    pub fn on_message(&self, role: Role, payload: &str, st: &mut EntityState) -> bool {
        let before = st.clone();
        match role {
            Role::Availability(i) => {
                let (tpl, on, off) = if i == 0 {
                    ("availability_template", self.str_or("payload_available", "online"), self.str_or("payload_not_available", "offline"))
                } else {
                    let a = self.cfg.get("availability").and_then(|l| l.get(i - 1)).cloned().unwrap_or_default();
                    let g = |k: &str, d: &str| a.get(k).map(as_string).unwrap_or_else(|| d.to_string());
                    // Per-entry templates are rare; Zigbee2MQTT's bridge state is JSON.
                    let v = match a.get("value_template").and_then(Value::as_str).and_then(|s| Template::parse(s).ok()) {
                        Some(t) => t.render(payload).map(|v| as_string(&v)).unwrap_or_default(),
                        None => payload.to_string(),
                    };
                    let (on, off) = (g("payload_available", "online"), g("payload_not_available", "offline"));
                    if v == on || v == off {
                        st.availability.insert(i, v == on);
                        st.last_available = Some(v == on);
                    }
                    return self.report(&before) != self.report(st);
                };
                let v = self.render(tpl, payload).map(|v| as_string(&v)).unwrap_or_default();
                if v == on || v == off {
                    st.availability.insert(i, v == on);
                    st.last_available = Some(v == on);
                }
                return self.report(&before) != self.report(st);
            }
            Role::Attributes => {
                let v = match self.templates.get("json_attributes_template") {
                    Some(t) => t.render(payload),
                    None => serde_json::from_str(payload).ok(),
                };
                if let Some(Value::Object(o)) = v {
                    for (k, v) in o {
                        st.attrs.insert(k, v);
                    }
                }
            }
            _ => match self.component {
                Component::Light => self.light_message(role, payload, st),
                Component::Switch | Component::BinarySensor => {
                    if role == Role::State {
                        let on = self.str_or("state_on", &self.str_or("payload_on", "ON"));
                        let off = self.str_or("state_off", &self.str_or("payload_off", "OFF"));
                        if let Some(v) = self.render("value_template", payload) {
                            let v = as_string(&v);
                            if v == on {
                                st.value = Some(json!("on"));
                            } else if v == off {
                                st.value = Some(json!("off"));
                            }
                        }
                    }
                }
                Component::Sensor => {
                    if role == Role::State {
                        if let Some(v) = self.render("value_template", payload) {
                            st.value = Some(match &v {
                                Value::String(s) => s.trim().parse::<f64>().ok().map(|n| json!(n)).unwrap_or(v),
                                _ => v,
                            });
                        }
                    }
                }
                Component::Cover => self.cover_message(role, payload, st),
                Component::Lock => {
                    if role == Role::State {
                        if let Some(v) = self.render("value_template", payload) {
                            let v = as_string(&v);
                            let map = [
                                ("state_locked", "LOCKED", "locked"),
                                ("state_unlocked", "UNLOCKED", "unlocked"),
                                ("state_locking", "LOCKING", "locking"),
                                ("state_unlocking", "UNLOCKING", "unlocking"),
                                ("state_jammed", "JAMMED", "jammed"),
                                ("state_open", "OPEN", "open"),
                            ];
                            if let Some((_, _, h2)) = map.iter().find(|(k, d, _)| self.str_or(k, d) == v) {
                                st.value = Some(json!(h2));
                            }
                        }
                    }
                }
                Component::Climate => self.climate_message(role, payload, st),
            },
        }
        self.report(&before) != self.report(st) || before.attrs != st.attrs
    }

    fn light_message(&self, role: Role, payload: &str, st: &mut EntityState) {
        let scale = self.f64_or("brightness_scale", 255.0);
        if self.json_schema {
            let Ok(Value::Object(o)) = serde_json::from_str::<Value>(payload) else { return };
            if let Some(s) = o.get("state").and_then(Value::as_str) {
                st.value = Some(json!(if s.eq_ignore_ascii_case("on") { "on" } else { "off" }));
            }
            if let Some(b) = o.get("brightness").and_then(as_f64) {
                st.attrs.insert("brightness".into(), json!((b * 255.0 / scale).round() as i64));
            }
            if let Some(m) = o.get("color_temp").and_then(as_f64) {
                st.attrs.insert("color_temp_k".into(), json!(color::mired_to_kelvin(m) as i64));
            }
            if let Some(c) = o.get("color").and_then(Value::as_object) {
                let f = |k: &str| c.get(k).and_then(as_f64);
                let hs = if let (Some(h), Some(s)) = (f("h").or(f("hue")), f("s").or(f("saturation"))) {
                    Some((h, s))
                } else if let (Some(x), Some(y)) = (f("x"), f("y")) {
                    let (r, g, b) = color::xy_to_rgb(x, y);
                    Some(color::rgb_to_hs(r, g, b))
                } else if let (Some(r), Some(g), Some(b)) = (f("r"), f("g"), f("b")) {
                    Some(color::rgb_to_hs(r as u8, g as u8, b as u8))
                } else {
                    None
                };
                if let Some((h, s)) = hs {
                    st.attrs.insert("hs".into(), json!([h, s]));
                }
            }
            if let Some(m) = o.get("color_mode").and_then(Value::as_str) {
                let m = if m == "color_temp" { "color_temp" } else { "hs" };
                st.attrs.insert("color_mode".into(), json!(m));
            }
            return;
        }
        match role {
            Role::State => {
                if let Some(v) = self.render_any(&["state_value_template", "value_template"], payload) {
                    let v = as_string(&v);
                    if v == self.str_or("payload_on", "ON") {
                        st.value = Some(json!("on"));
                    } else if v == self.str_or("payload_off", "OFF") {
                        st.value = Some(json!("off"));
                    }
                }
            }
            Role::Brightness => {
                if let Some(b) = self.render("brightness_value_template", payload).as_ref().and_then(as_f64) {
                    st.attrs.insert("brightness".into(), json!((b * 255.0 / scale).round() as i64));
                }
            }
            Role::ColorTemp => {
                if let Some(m) = self.render("color_temp_value_template", payload).as_ref().and_then(as_f64) {
                    st.attrs.insert("color_temp_k".into(), json!(color::mired_to_kelvin(m) as i64));
                    st.attrs.insert("color_mode".into(), json!("color_temp"));
                }
            }
            Role::Rgb => {
                if let Some(v) = self.render("rgb_value_template", payload) {
                    let parts: Vec<u8> = as_string(&v).split(',').filter_map(|p| p.trim().parse().ok()).collect();
                    if let [r, g, b] = parts[..] {
                        let (h, s) = color::rgb_to_hs(r, g, b);
                        st.attrs.insert("hs".into(), json!([h, s]));
                        st.attrs.insert("color_mode".into(), json!("hs"));
                    }
                }
            }
            _ => {}
        }
    }

    fn cover_message(&self, role: Role, payload: &str, st: &mut EntityState) {
        match role {
            Role::State => {
                if let Some(v) = self.render("value_template", payload) {
                    let v = as_string(&v);
                    let map = [
                        ("state_open", "open", "open"),
                        ("state_opening", "opening", "opening"),
                        ("state_closed", "closed", "closed"),
                        ("state_closing", "closing", "closing"),
                        ("state_stopped", "stopped", "stopped"),
                    ];
                    if let Some((_, _, h2)) = map.iter().find(|(k, d, _)| self.str_or(k, d) == v) {
                        st.value = Some(json!(h2));
                    } else if v == self.str_or("payload_open", "OPEN") {
                        st.value = Some(json!("open"));
                    } else if v == self.str_or("payload_close", "CLOSE") {
                        st.value = Some(json!("closed"));
                    }
                }
            }
            Role::Position => {
                if let Some(p) = self.render("position_template", payload).as_ref().and_then(as_f64) {
                    let (open, closed) = (self.f64_or("position_open", 100.0), self.f64_or("position_closed", 0.0));
                    let pct = if open == closed { 0.0 } else { ((p - closed) / (open - closed) * 100.0).clamp(0.0, 100.0) };
                    st.attrs.insert("position".into(), json!(pct.round() as i64));
                    if !self.cfg.contains_key("state_topic") {
                        st.value = Some(json!(if pct > 0.0 { "open" } else { "closed" }));
                    }
                }
            }
            _ => {}
        }
    }

    fn climate_message(&self, role: Role, payload: &str, st: &mut EntityState) {
        match role {
            Role::Mode => {
                if let Some(v) = self.render("mode_state_template", payload) {
                    st.value = Some(json!(as_string(&v).to_lowercase()));
                }
            }
            Role::TargetTemp => {
                if let Some(t) = self.render("temperature_state_template", payload).as_ref().and_then(as_f64) {
                    st.attrs.insert("temperature".into(), json!(t));
                }
            }
            Role::CurrentTemp => {
                if let Some(t) = self.render("current_temperature_template", payload).as_ref().and_then(as_f64) {
                    st.attrs.insert("current_temperature".into(), json!(t));
                }
            }
            Role::Action => {
                if let Some(v) = self.render("action_template", payload) {
                    st.attrs.insert("hvac_action".into(), json!(as_string(&v).to_lowercase()));
                }
            }
            _ => {}
        }
    }

    /// Translate a Hydrogen command into MQTT publishes. In optimistic mode the
    /// resulting state is applied to `st` directly.
    pub fn command(&self, service: &str, data: &Value, st: &mut EntityState) -> Result<Vec<(String, String)>, String> {
        let topic = |k: &str| self.str(k).map(str::to_string).ok_or_else(|| format!("device has no {k}"));
        let d = |k: &str| data.get(k).and_then(Value::as_f64);
        let mut out = Vec::new();
        match (self.component, service) {
            (Component::Light, "turn_on" | "turn_off") => {
                let on = service == "turn_on";
                let scale = self.f64_or("brightness_scale", 255.0);
                if self.json_schema {
                    let mut p = json!({"state": if on { "ON" } else { "OFF" }});
                    if let Some(t) = d("transition") {
                        p["transition"] = json!(t);
                    }
                    if on {
                        if let Some(b) = d("brightness") {
                            p["brightness"] = json!((b * scale / 255.0).round() as i64);
                        }
                        if let Some(k) = d("color_temp_k") {
                            p["color_temp"] = json!(color::kelvin_to_mired(k) as i64);
                        }
                        if let Some(hs) = data.get("hs").and_then(Value::as_array) {
                            let h = hs.first().and_then(Value::as_f64).unwrap_or(0.0);
                            let s = hs.get(1).and_then(Value::as_f64).unwrap_or(0.0);
                            let modes = self.color_modes();
                            p["color"] = if modes.iter().any(|m| m == "hs") {
                                json!({"h": h, "s": s})
                            } else if modes.iter().any(|m| m == "xy") {
                                let (r, g, b) = color::hs_to_rgb(h, s);
                                let (x, y) = color::rgb_to_xy(r, g, b);
                                json!({"x": x, "y": y})
                            } else {
                                let (r, g, b) = color::hs_to_rgb(h, s);
                                json!({"r": r, "g": g, "b": b})
                            };
                        }
                    }
                    out.push((topic("command_topic")?, p.to_string()));
                } else {
                    let payload = if on { self.str_or("payload_on", "ON") } else { self.str_or("payload_off", "OFF") };
                    out.push((topic("command_topic")?, payload));
                    if on {
                        if let (Some(b), Some(t)) = (d("brightness"), self.str("brightness_command_topic")) {
                            out.push((t.to_string(), ((b * scale / 255.0).round() as i64).to_string()));
                        }
                        if let (Some(k), Some(t)) = (d("color_temp_k"), self.str("color_temp_command_topic")) {
                            out.push((t.to_string(), (color::kelvin_to_mired(k) as i64).to_string()));
                        }
                        if let (Some(hs), Some(t)) = (data.get("hs").and_then(Value::as_array), self.str("rgb_command_topic")) {
                            let (r, g, b) = color::hs_to_rgb(hs.first().and_then(Value::as_f64).unwrap_or(0.0), hs.get(1).and_then(Value::as_f64).unwrap_or(0.0));
                            out.push((t.to_string(), format!("{r},{g},{b}")));
                        }
                    }
                }
                if self.optimistic {
                    st.value = Some(json!(if on { "on" } else { "off" }));
                    if let Some(b) = d("brightness") {
                        st.attrs.insert("brightness".into(), json!(b as i64));
                    }
                }
            }
            (Component::Switch, "turn_on" | "turn_off") => {
                let on = service == "turn_on";
                out.push((topic("command_topic")?, if on { self.str_or("payload_on", "ON") } else { self.str_or("payload_off", "OFF") }));
                if self.optimistic {
                    st.value = Some(json!(if on { "on" } else { "off" }));
                }
            }
            (Component::Cover, "open" | "close" | "stop") => {
                let p = match service {
                    "open" => self.str_or("payload_open", "OPEN"),
                    "close" => self.str_or("payload_close", "CLOSE"),
                    _ => self.str_or("payload_stop", "STOP"),
                };
                out.push((topic("command_topic")?, p));
                if self.optimistic {
                    st.value = Some(json!(match service { "open" => "open", "close" => "closed", _ => "stopped" }));
                }
            }
            (Component::Cover, "set_position") => {
                let pct = d("position").ok_or("position is required")?;
                let (open, closed) = (self.f64_or("position_open", 100.0), self.f64_or("position_closed", 0.0));
                let raw = closed + (open - closed) * pct / 100.0;
                out.push((topic("set_position_topic")?, (raw.round() as i64).to_string()));
                if self.optimistic {
                    st.attrs.insert("position".into(), json!(pct as i64));
                    st.value = Some(json!(if pct > 0.0 { "open" } else { "closed" }));
                }
            }
            (Component::Lock, "lock" | "unlock" | "open") => {
                let p = match service {
                    "lock" => self.str_or("payload_lock", "LOCK"),
                    "unlock" => self.str_or("payload_unlock", "UNLOCK"),
                    _ => self.str_or("payload_open", "OPEN"),
                };
                out.push((topic("command_topic")?, p));
                if self.optimistic {
                    st.value = Some(json!(match service { "lock" => "locked", "unlock" => "unlocked", _ => "open" }));
                }
            }
            (Component::Climate, "set_mode" | "turn_on" | "turn_off") => {
                let mode = match service {
                    "turn_off" => "off".to_string(),
                    "turn_on" => {
                        let modes = self.cfg.get("modes").and_then(Value::as_array).cloned().unwrap_or_default();
                        let has = |m: &str| modes.iter().any(|v| v == m);
                        if has("heat") { "heat".into() } else if has("auto") { "auto".into() } else { modes.iter().filter_map(Value::as_str).find(|m| *m != "off").unwrap_or("heat").to_string() }
                    }
                    _ => data.get("mode").and_then(Value::as_str).ok_or("mode is required")?.to_string(),
                };
                out.push((topic("mode_command_topic")?, mode.clone()));
                if self.optimistic || !self.cfg.contains_key("mode_state_topic") {
                    st.value = Some(json!(mode));
                }
            }
            (Component::Climate, "set_temperature") => {
                let t = d("temperature").ok_or("temperature is required")?;
                out.push((topic("temperature_command_topic")?, format!("{t}")));
                if self.optimistic || !self.cfg.contains_key("temperature_state_topic") {
                    st.attrs.insert("temperature".into(), json!(t));
                }
            }
            (c, s) => return Err(format!("{c:?} does not support {s}")),
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z2m_light() -> Mapped {
        let cfg = json!({
            "availability": [{"topic": "zigbee2mqtt/bridge/state", "value_template": "{{ value_json.state }}"}],
            "brightness": true, "brightness_scale": 254,
            "command_topic": "zigbee2mqtt/Hallway Light/set",
            "device": {"identifiers": ["zigbee2mqtt_0x0017880104e45517"], "manufacturer": "Philips", "model": "Hue White and color ambiance", "name": "Hallway Light"},
            "max_mireds": 500, "min_mireds": 153,
            "name": null, "schema": "json",
            "state_topic": "zigbee2mqtt/Hallway Light",
            "supported_color_modes": ["xy", "color_temp"],
            "unique_id": "0x0017880104e45517_light_zigbee2mqtt"
        });
        Mapped::from_config("light", Some("0x0017880104e45517"), "light", cfg.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn zigbee2mqtt_light() {
        let m = z2m_light();
        assert_eq!(m.info.name, "Hallway Light");
        assert_eq!(m.info.capabilities, json!({"brightness": true, "color_temp_k": [2000.0, 6536.0], "color": "hs"}));
        let mut st = EntityState::default();
        m.on_message(Role::Availability(1), r#"{"state":"online"}"#, &mut st);
        assert!(m.on_message(Role::State, r#"{"state":"ON","brightness":254,"color_temp":370,"color_mode":"color_temp"}"#, &mut st));
        assert_eq!(m.report(&st), json!("on"));
        assert_eq!(st.attrs["brightness"], json!(255));
        assert_eq!(st.attrs["color_temp_k"], json!(2703));
        // Same payload again: nothing changes.
        assert!(!m.on_message(Role::State, r#"{"state":"ON","brightness":254,"color_temp":370,"color_mode":"color_temp"}"#, &mut st));

        let cmds = m.command("turn_on", &json!({"brightness": 128, "hs": [0, 100]}), &mut st).unwrap();
        assert_eq!(cmds[0].0, "zigbee2mqtt/Hallway Light/set");
        let p: Value = serde_json::from_str(&cmds[0].1).unwrap();
        assert_eq!(p["state"], "ON");
        assert_eq!(p["brightness"], 127);
        assert!((p["color"]["x"].as_f64().unwrap() - 0.64).abs() < 0.01);

        assert!(m.on_message(Role::Availability(1), r#"{"state":"offline"}"#, &mut st));
        assert_eq!(m.report(&st), json!("unavailable"));
    }

    #[test]
    fn tasmota_switch_abbreviated() {
        let cfg = json!({
            "name": "Kitchen Plug", "~": "tasmota_ABC123/",
            "stat_t": "~tele/STATE", "val_tpl": "{{value_json.POWER}}",
            "cmd_t": "~cmnd/POWER", "pl_on": "ON", "pl_off": "OFF",
            "avty_t": "~tele/LWT", "pl_avail": "Online", "pl_not_avail": "Offline",
            "uniq_id": "ABC123_RL_1",
            "dev": {"ids": ["ABC123"], "name": "Kitchen Plug", "mdl": "Sonoff S31", "sw": "13.0.0", "mf": "Tasmota"}
        });
        let m = Mapped::from_config("switch", Some("ABC123"), "ABC123_RL_1", cfg.to_string().as_bytes()).unwrap();
        let subs = m.subscriptions();
        assert!(subs.contains(&("tasmota_ABC123/tele/STATE".into(), Role::State)));
        assert!(subs.contains(&("tasmota_ABC123/tele/LWT".into(), Role::Availability(0))));
        let mut st = EntityState::default();
        m.on_message(Role::Availability(0), "Online", &mut st);
        m.on_message(Role::State, r#"{"POWER":"ON","Time":"x"}"#, &mut st);
        assert_eq!(m.report(&st), json!("on"));
        assert_eq!(m.device.as_ref().unwrap().model.as_deref(), Some("Sonoff S31"));
        let cmds = m.command("turn_off", &Value::Null, &mut st).unwrap();
        assert_eq!(cmds, vec![("tasmota_ABC123/cmnd/POWER".to_string(), "OFF".to_string())]);
    }

    #[test]
    fn esphome_sensor_and_cover() {
        let cfg = json!({
            "dev_cla": "temperature", "unit_of_meas": "°C", "name": "Living Temp",
            "stat_t": "livingroom/sensor/living_temp/state", "avty_t": "livingroom/status",
            "uniq_id": "ESPsensorliving_temp", "dev": {"ids": "a4cf12", "name": "livingroom", "sw": "esphome v2024", "mdl": "esp32dev", "mf": "espressif"}
        });
        let m = Mapped::from_config("sensor", Some("livingroom"), "living_temp", cfg.to_string().as_bytes()).unwrap();
        assert_eq!(m.info.unit.as_deref(), Some("°C"));
        let mut st = EntityState::default();
        m.on_message(Role::State, "21.37", &mut st);
        assert_eq!(m.report(&st), json!(21.37));

        let cfg = json!({
            "name": "Blinds", "cmd_t": "x/cover/blinds/command", "stat_t": "x/cover/blinds/state",
            "pos_t": "x/cover/blinds/position/state", "set_pos_t": "x/cover/blinds/position/command",
            "uniq_id": "blinds1"
        });
        let m = Mapped::from_config("cover", None, "blinds", cfg.to_string().as_bytes()).unwrap();
        assert_eq!(m.info.capabilities, json!({"position": true}));
        m.on_message(Role::State, "open", &mut st);
        m.on_message(Role::Position, "40", &mut st);
        assert_eq!((m.report(&st), st.attrs["position"].clone()), (json!("open"), json!(40)));
        let c = m.command("set_position", &json!({"position": 75}), &mut st).unwrap();
        assert_eq!(c, vec![("x/cover/blinds/position/command".into(), "75".into())]);
    }

    #[test]
    fn climate_and_lock() {
        let cfg = json!({
            "name": "TRV", "uniq_id": "trv1", "modes": ["off", "heat", "auto"],
            "mode_stat_t": "z/trv", "mode_stat_tpl": "{{ value_json.system_mode }}", "mode_cmd_t": "z/trv/set/system_mode",
            "temp_stat_t": "z/trv", "temp_stat_tpl": "{{ value_json.current_heating_setpoint }}", "temp_cmd_t": "z/trv/set/current_heating_setpoint",
            "curr_temp_t": "z/trv", "curr_temp_tpl": "{{ value_json.local_temperature }}",
            "min_temp": 5, "max_temp": 30, "temp_step": 0.5
        });
        let m = Mapped::from_config("climate", None, "trv", cfg.to_string().as_bytes()).unwrap();
        let mut st = EntityState::default();
        let p = r#"{"system_mode":"heat","current_heating_setpoint":21,"local_temperature":19.5}"#;
        m.on_message(Role::Mode, p, &mut st);
        m.on_message(Role::TargetTemp, p, &mut st);
        m.on_message(Role::CurrentTemp, p, &mut st);
        assert_eq!(m.report(&st), json!("heat"));
        assert_eq!(st.attrs["current_temperature"], json!(19.5));
        let c = m.command("set_temperature", &json!({"temperature": 22.5}), &mut st).unwrap();
        assert_eq!(c[0].1, "22.5");

        let cfg = json!({"name": "Door", "uniq_id": "lock1", "cmd_t": "l/set", "stat_t": "l/state"});
        let m = Mapped::from_config("lock", None, "door", cfg.to_string().as_bytes()).unwrap();
        m.on_message(Role::State, "UNLOCKED", &mut st);
        assert_eq!(m.report(&st), json!("unlocked"));
        assert_eq!(m.command("lock", &Value::Null, &mut st).unwrap()[0].1, "LOCK");
    }

    #[test]
    fn optimistic_switch_without_state_topic() {
        let cfg = json!({"name": "Relay", "cmd_t": "r/set", "uniq_id": "r1"});
        let m = Mapped::from_config("switch", None, "r", cfg.to_string().as_bytes()).unwrap();
        assert!(m.optimistic);
        let mut st = EntityState::default();
        m.command("turn_on", &Value::Null, &mut st).unwrap();
        assert_eq!(m.report(&st), json!("on"));
    }
}
