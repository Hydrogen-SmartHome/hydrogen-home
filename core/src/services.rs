//! Service calls: resolve targets, validate, and dispatch commands to the owning integration.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::{mpsc, oneshot};

use crate::model::{Entity, EntityKind};
use crate::App;

/// A command sent to an integration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Command {
    pub id: u64,
    pub entity_id: String,
    pub unique_id: String,
    pub service: String,
    #[serde(default)]
    pub data: Value,
}

/// What an integration answered: optional result data, or an error message.
pub type Reply = Result<Value, String>;
pub type Request = (Command, oneshot::Sender<Reply>);

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ServiceError {
    #[error("unknown entity {0}")]
    UnknownEntity(String),
    #[error("{0} does not support {1}")]
    Unsupported(String, String),
    #[error("no target entities")]
    NoTarget,
    #[error("integration {0} is not running")]
    Offline(String),
    #[error("{0} did not respond in time")]
    Timeout(String),
    #[error("{0}")]
    Failed(String),
    #[error("invalid data: {0}")]
    Invalid(String),
}

/// Routes commands to integrations. In-process integrations and the MQTT bridge
/// both register a channel here under the integration's name.
#[derive(Default)]
pub struct Hub {
    sinks: RwLock<HashMap<String, mpsc::Sender<Request>>>,
    next_id: AtomicU64,
}

impl Hub {
    pub fn register(&self, integration: &str) -> mpsc::Receiver<Request> {
        let (tx, rx) = mpsc::channel(64);
        self.sinks.write().unwrap().insert(integration.to_string(), tx);
        rx
    }

    pub fn unregister(&self, integration: &str) {
        self.sinks.write().unwrap().remove(integration);
    }

    pub fn is_registered(&self, integration: &str) -> bool {
        self.sinks.read().unwrap().get(integration).is_some_and(|s| !s.is_closed())
    }

    pub fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub async fn send(&self, e: &Entity, service: &str, data: Value, timeout: Duration) -> Result<(), ServiceError> {
        let sink = self.sinks.read().unwrap().get(&e.integration).cloned();
        let Some(sink) = sink else { return Err(ServiceError::Offline(e.integration.clone())) };
        let cmd = Command { id: self.next_id(), entity_id: e.id.clone(), unique_id: e.unique_id.clone(), service: service.into(), data };
        let (tx, rx) = oneshot::channel();
        sink.send((cmd, tx)).await.map_err(|_| ServiceError::Offline(e.integration.clone()))?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(_))) => Ok(()),
            Ok(Ok(Err(msg))) => Err(ServiceError::Failed(msg)),
            Ok(Err(_)) => Err(ServiceError::Offline(e.integration.clone())),
            Err(_) => Err(ServiceError::Timeout(e.id.clone())),
        }
    }
}

impl Hub {
    /// Ask an integration to do something that isn't about one entity (start pairing,
    /// commission a device...). Sent on `h2/<name>/action`; the reply may carry data.
    pub async fn action(&self, integration: &str, action: &str, data: Value, timeout: Duration) -> Result<Value, ServiceError> {
        let sink = self.sinks.read().unwrap().get(integration).cloned();
        let Some(sink) = sink else { return Err(ServiceError::Offline(integration.to_string())) };
        let cmd = Command { id: self.next_id(), entity_id: String::new(), unique_id: String::new(), service: action.into(), data };
        let (tx, rx) = oneshot::channel();
        sink.send((cmd, tx)).await.map_err(|_| ServiceError::Offline(integration.to_string()))?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(msg))) => Err(ServiceError::Failed(msg)),
            Ok(Err(_)) => Err(ServiceError::Offline(integration.to_string())),
            Err(_) => Err(ServiceError::Timeout(integration.to_string())),
        }
    }
}

/// Which entities a service call applies to.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Target {
    #[serde(default, deserialize_with = "one_or_many")]
    pub entity_id: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many")]
    pub area_id: Vec<String>,
}

fn one_or_many<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Option::<OneOrMany>::deserialize(d)? {
        None => vec![],
        Some(OneOrMany::One(s)) => vec![s],
        Some(OneOrMany::Many(v)) => v,
    })
}

#[derive(Debug, Serialize)]
pub struct CallResult {
    pub entity_id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn num(data: &Map<String, Value>, key: &str) -> Option<f64> {
    data.get(key).and_then(Value::as_f64)
}

/// Validate and normalise service data. Lights: `brightness_pct` becomes
/// `brightness` (0-255), values are clamped to sane ranges.
pub fn normalize_data(kind: EntityKind, service: &str, data: Value) -> Result<Value, ServiceError> {
    let mut d = match data {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => return Err(ServiceError::Invalid("data must be an object".into())),
    };
    match (kind, service) {
        (EntityKind::Light, "turn_on") => {
            if let Some(p) = num(&d, "brightness_pct") {
                d.remove("brightness_pct");
                d.insert("brightness".into(), json!((p.clamp(0.0, 100.0) * 255.0 / 100.0).round() as i64));
            }
            if let Some(b) = num(&d, "brightness") {
                d.insert("brightness".into(), json!(b.clamp(0.0, 255.0).round() as i64));
            }
            if let Some(k) = num(&d, "color_temp_k") {
                d.insert("color_temp_k".into(), json!(k.clamp(1000.0, 12000.0).round() as i64));
            }
            if let Some(hs) = d.get("hs").and_then(Value::as_array) {
                let (Some(h), Some(s)) = (hs.first().and_then(Value::as_f64), hs.get(1).and_then(Value::as_f64)) else {
                    return Err(ServiceError::Invalid("hs must be [hue, saturation]".into()));
                };
                d.insert("hs".into(), json!([h.rem_euclid(360.0), s.clamp(0.0, 100.0)]));
            }
        }
        (EntityKind::Cover, "set_position") => {
            let p = num(&d, "position").ok_or_else(|| ServiceError::Invalid("position is required".into()))?;
            d.insert("position".into(), json!(p.clamp(0.0, 100.0).round() as i64));
        }
        (EntityKind::Climate, "set_temperature") => {
            if num(&d, "temperature").is_none() && num(&d, "target_low").is_none() {
                return Err(ServiceError::Invalid("temperature is required".into()));
            }
        }
        (EntityKind::Climate, "set_mode") => {
            let m = d.get("mode").and_then(Value::as_str).unwrap_or_default();
            if !EntityKind::Climate.allowed_states().unwrap().contains(&m) {
                return Err(ServiceError::Invalid(format!("unknown mode {m:?}")));
            }
        }
        (EntityKind::MediaPlayer, "set_volume") => {
            let v = num(&d, "volume").ok_or_else(|| ServiceError::Invalid("volume is required".into()))?;
            d.insert("volume".into(), json!(v.clamp(0.0, 1.0)));
        }
        _ => {}
    }
    Ok(Value::Object(d))
}

/// Resolve `toggle` to a concrete service based on current state.
fn resolve_toggle(app: &App, e: &Entity, service: &str) -> String {
    if service != "toggle" {
        return service.to_string();
    }
    let state = app.states.get(&e.id);
    let v = state.as_ref().and_then(|s| s.value.as_str()).unwrap_or("");
    match e.kind {
        EntityKind::Cover => if v == "open" || v == "opening" { "close" } else { "open" }.into(),
        _ => if v == "on" { "turn_off" } else { "turn_on" }.into(),
    }
}

pub fn resolve_targets(app: &App, domain: &str, target: &Target) -> Result<Vec<Entity>, ServiceError> {
    let kind = EntityKind::parse(domain);
    let mut out: Vec<Entity> = Vec::new();
    for id in &target.entity_id {
        let e = app.registry.entity(id).ok_or_else(|| ServiceError::UnknownEntity(id.clone()))?;
        out.push(e);
    }
    for area in &target.area_id {
        out.extend(app.registry.entities_in_area(area).into_iter().filter(|e| Some(e.kind) == kind && !e.hidden));
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    if out.is_empty() {
        return Err(ServiceError::NoTarget);
    }
    Ok(out)
}

/// Call `domain.service` on the target entities. The domain is an entity kind;
/// entities of a different kind are rejected.
pub async fn call(app: &App, domain: &str, service: &str, target: &Target, data: Value) -> Result<Vec<CallResult>, ServiceError> {
    let entities = resolve_targets(app, domain, target)?;
    for e in &entities {
        if e.kind.as_str() != domain || !e.kind.services().contains(&service) {
            return Err(ServiceError::Unsupported(e.id.clone(), format!("{domain}.{service}")));
        }
    }
    app.metrics.service_calls.fetch_add(1, Ordering::Relaxed);
    let timeout = Duration::from_millis(app.config.command_timeout_ms);
    let calls = entities.iter().map(|e| {
        let service = resolve_toggle(app, e, service);
        let data = normalize_data(e.kind, &service, data.clone());
        async move {
            let r = match data {
                Ok(d) => app.hub.send(e, &service, d, timeout).await,
                Err(err) => Err(err),
            };
            CallResult { entity_id: e.id.clone(), ok: r.is_ok(), error: r.err().map(|x| x.to_string()) }
        }
    });
    let results = futures_util::future::join_all(calls).await;
    let failed = results.iter().filter(|r| !r.ok).count();
    if failed > 0 {
        app.metrics.service_errors.fetch_add(failed as u64, Ordering::Relaxed);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_data_is_normalised() {
        let d = normalize_data(EntityKind::Light, "turn_on", json!({"brightness_pct": 50, "hs": [400, 120]})).unwrap();
        assert_eq!(d, json!({"brightness": 128, "hs": [40.0, 100.0]}));
        assert!(normalize_data(EntityKind::Cover, "set_position", json!({})).is_err());
        assert!(normalize_data(EntityKind::Climate, "set_mode", json!({"mode": "party"})).is_err());
        assert!(normalize_data(EntityKind::Light, "turn_on", json!(5)).is_err());
    }

    #[test]
    fn target_accepts_one_or_many() {
        let t: Target = serde_json::from_value(json!({"entity_id": "light.a"})).unwrap();
        assert_eq!(t.entity_id, vec!["light.a"]);
        let t: Target = serde_json::from_value(json!({"entity_id": ["a", "b"], "area_id": "kitchen"})).unwrap();
        assert_eq!((t.entity_id.len(), t.area_id.len()), (2, 1));
    }
}
