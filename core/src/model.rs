//! Entity model: floors contain areas, devices sit in areas, devices own entities.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub type Attributes = Map<String, Value>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Light,
    Switch,
    Sensor,
    BinarySensor,
    Climate,
    Cover,
    Lock,
    MediaPlayer,
    Camera,
}

impl EntityKind {
    pub const ALL: [EntityKind; 9] = [
        Self::Light,
        Self::Switch,
        Self::Sensor,
        Self::BinarySensor,
        Self::Climate,
        Self::Cover,
        Self::Lock,
        Self::MediaPlayer,
        Self::Camera,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Switch => "switch",
            Self::Sensor => "sensor",
            Self::BinarySensor => "binary_sensor",
            Self::Climate => "climate",
            Self::Cover => "cover",
            Self::Lock => "lock",
            Self::MediaPlayer => "media_player",
            Self::Camera => "camera",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// Services an entity of this kind accepts.
    pub fn services(self) -> &'static [&'static str] {
        match self {
            Self::Light => &["turn_on", "turn_off", "toggle"],
            Self::Switch => &["turn_on", "turn_off", "toggle"],
            Self::Climate => &["set_temperature", "set_mode", "turn_on", "turn_off"],
            Self::Cover => &["open", "close", "stop", "set_position", "toggle"],
            Self::Lock => &["lock", "unlock", "open"],
            Self::MediaPlayer => &[
                "turn_on", "turn_off", "play", "pause", "stop", "next", "previous", "set_volume",
                "mute", "select_source",
            ],
            Self::Camera => &["snapshot"],
            Self::Sensor | Self::BinarySensor => &[],
        }
    }

    /// The allowed string values of this kind's state, or `None` if it is free-form.
    pub fn allowed_states(self) -> Option<&'static [&'static str]> {
        Some(match self {
            Self::Light | Self::Switch | Self::BinarySensor => &["on", "off"],
            Self::Cover => &["open", "closed", "opening", "closing", "stopped"],
            Self::Lock => &["locked", "unlocked", "locking", "unlocking", "jammed", "open"],
            Self::Climate => &["off", "heat", "cool", "heat_cool", "auto", "dry", "fan_only"],
            Self::MediaPlayer => &["off", "on", "idle", "playing", "paused", "buffering"],
            Self::Camera => &["idle", "streaming", "recording"],
            Self::Sensor => return None,
        })
    }
}

impl std::fmt::Display for EntityKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Values every entity may report regardless of kind.
pub const UNAVAILABLE: &str = "unavailable";
pub const UNKNOWN: &str = "unknown";

/// Normalise a reported state value for `kind`. Booleans become "on"/"off" for
/// binary kinds, numeric strings become numbers for sensors. Returns an error
/// message for values the kind cannot hold.
pub fn normalize_state(kind: EntityKind, value: Value) -> Result<Value, String> {
    if let Value::String(s) = &value {
        if s == UNAVAILABLE || s == UNKNOWN {
            return Ok(value);
        }
    }
    match kind {
        EntityKind::Sensor => match value {
            Value::String(s) => match s.trim().parse::<f64>() {
                Ok(n) if n.is_finite() => Ok(number(n)),
                _ => Ok(Value::String(s)),
            },
            Value::Number(n) => Ok(n.as_f64().filter(|f| f.is_finite()).map(number).unwrap_or(Value::Null)),
            Value::Null => Ok(value),
            Value::Bool(b) => Ok(Value::Bool(b)),
            other => Err(format!("sensor state must be a scalar, got {other}")),
        },
        _ => {
            let allowed = kind.allowed_states().unwrap_or(&[]);
            let s = match value {
                Value::Bool(b) if allowed.contains(&"on") => (if b { "on" } else { "off" }).to_string(),
                Value::String(s) => s.to_ascii_lowercase(),
                Value::Null => return Ok(Value::String(UNKNOWN.into())),
                other => return Err(format!("{kind} state must be a string, got {other}")),
            };
            if allowed.contains(&s.as_str()) {
                Ok(Value::String(s))
            } else {
                Err(format!("{kind} state must be one of {allowed:?}, got {s:?}"))
            }
        }
    }
}

fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map(Value::Number).unwrap_or(Value::Null)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Floor {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub level: i64,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub floor_id: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub integration: String,
    pub unique_id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub sw_version: Option<String>,
    pub area_id: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    pub integration: String,
    pub unique_id: String,
    pub device_id: Option<String>,
    /// Explicit area. When `None` the entity inherits its device's area.
    pub area_id: Option<String>,
    pub kind: EntityKind,
    pub name: String,
    pub icon: Option<String>,
    pub device_class: Option<String>,
    pub unit: Option<String>,
    /// Kind-specific feature description, see docs/protocol.md.
    pub capabilities: Value,
    pub hidden: bool,
    pub created_at: i64,
}

/// A state snapshot. Immutable once created; the store swaps whole `Arc<State>`s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    #[serde(rename = "v")]
    pub value: Value,
    #[serde(rename = "a", default)]
    pub attributes: Attributes,
    /// When `value` last changed.
    #[serde(rename = "c")]
    pub last_changed: i64,
    /// When the value or any attribute last changed.
    #[serde(rename = "u")]
    pub last_updated: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kinds_roundtrip() {
        for k in EntityKind::ALL {
            assert_eq!(EntityKind::parse(k.as_str()), Some(k));
            assert_eq!(serde_json::to_value(k).unwrap(), json!(k.as_str()));
        }
    }

    #[test]
    fn normalizes_states() {
        assert_eq!(normalize_state(EntityKind::Light, json!(true)).unwrap(), json!("on"));
        assert_eq!(normalize_state(EntityKind::Switch, json!("OFF")).unwrap(), json!("off"));
        assert!(normalize_state(EntityKind::Light, json!("dim")).is_err());
        assert_eq!(normalize_state(EntityKind::Sensor, json!("21.5")).unwrap(), json!(21.5));
        assert_eq!(normalize_state(EntityKind::Sensor, json!("20")).unwrap(), json!(20));
        assert_eq!(normalize_state(EntityKind::Sensor, json!(20.0)).unwrap(), json!(20));
        assert_eq!(normalize_state(EntityKind::Sensor, json!("cloudy")).unwrap(), json!("cloudy"));
        assert_eq!(normalize_state(EntityKind::Cover, json!("unavailable")).unwrap(), json!("unavailable"));
        assert_eq!(normalize_state(EntityKind::Lock, json!(null)).unwrap(), json!("unknown"));
    }
}
