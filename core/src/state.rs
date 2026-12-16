//! In-memory state store and event bus.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use serde::Serialize;
use serde_json::{Map, Value};
use tokio::sync::broadcast;

use crate::model::{Attributes, State};
use crate::util::now_ms;

#[derive(Debug, Clone, PartialEq)]
pub struct StateChange {
    pub entity_id: String,
    pub old: Option<Arc<State>>,
    /// `None` when the entity was removed.
    pub new: Option<Arc<State>>,
}

impl StateChange {
    pub fn value_changed(&self) -> bool {
        self.old.as_ref().map(|s| &s.value) != self.new.as_ref().map(|s| &s.value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistryKind {
    Floor,
    Area,
    Device,
    Entity,
    Automation,
    Scene,
}

#[derive(Debug, Clone)]
pub enum Event {
    State(Arc<StateChange>),
    Registry { kind: RegistryKind, id: String, removed: bool },
    /// Momentary device event (button press, doorbell ring...).
    Device { entity_id: String, event: String, data: Value },
    Integration { name: String, online: bool },
    /// A message for the people in the house (from an automation's notify action).
    Notification { title: Option<String>, message: String },
}

#[derive(Clone)]
pub struct Bus(broadcast::Sender<Event>);

impl Bus {
    pub fn new(capacity: usize) -> Self {
        Self(broadcast::channel(capacity).0)
    }
    pub fn send(&self, e: Event) {
        // An error only means nobody is listening, which is fine.
        let _ = self.0.send(e);
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.subscribe()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrMode {
    /// The given attributes become the full attribute set.
    Replace,
    /// The given attributes are merged in; `null` deletes a key.
    Merge,
}

pub struct StateStore {
    map: RwLock<HashMap<String, Arc<State>>>,
    bus: Bus,
}

impl StateStore {
    pub fn new(bus: Bus) -> Self {
        Self { map: RwLock::new(HashMap::new()), bus }
    }

    pub fn get(&self, entity_id: &str) -> Option<Arc<State>> {
        self.map.read().unwrap().get(entity_id).cloned()
    }

    pub fn all(&self) -> Vec<(String, Arc<State>)> {
        self.map.read().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    pub fn len(&self) -> usize {
        self.map.read().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Load a persisted state without emitting an event (startup restore).
    pub fn restore(&self, entity_id: String, state: State) {
        self.map.write().unwrap().insert(entity_id, Arc::new(state));
    }

    /// Set an entity's state. Emits an event and returns the change only if
    /// something actually changed.
    pub fn set(
        &self,
        entity_id: &str,
        value: Value,
        attributes: Option<Attributes>,
        mode: AttrMode,
    ) -> Option<Arc<StateChange>> {
        let now = now_ms();
        let mut map = self.map.write().unwrap();
        let old = map.get(entity_id).cloned();

        let attrs = match (&old, attributes, mode) {
            (_, Some(a), AttrMode::Replace) => strip_nulls(a),
            (Some(o), Some(a), AttrMode::Merge) => {
                let mut merged = o.attributes.clone();
                for (k, v) in a {
                    if v.is_null() {
                        merged.remove(&k);
                    } else {
                        merged.insert(k, v);
                    }
                }
                merged
            }
            (None, Some(a), AttrMode::Merge) => strip_nulls(a),
            (Some(o), None, _) => o.attributes.clone(),
            (None, None, _) => Map::new(),
        };

        let (last_changed, last_updated) = match &old {
            Some(o) if o.value == value && o.attributes == attrs => return None,
            Some(o) if o.value == value => (o.last_changed, now),
            _ => (now, now),
        };

        let new = Arc::new(State { value, attributes: attrs, last_changed, last_updated });
        map.insert(entity_id.to_string(), new.clone());
        let change = Arc::new(StateChange { entity_id: entity_id.to_string(), old, new: Some(new) });
        // Sent under the lock so subscribers see changes in store order.
        self.bus.send(Event::State(change.clone()));
        Some(change)
    }

    pub fn remove(&self, entity_id: &str) -> Option<Arc<StateChange>> {
        let mut map = self.map.write().unwrap();
        let old = map.remove(entity_id)?;
        let change = Arc::new(StateChange { entity_id: entity_id.to_string(), old: Some(old), new: None });
        self.bus.send(Event::State(change.clone()));
        Some(change)
    }
}

fn strip_nulls(mut a: Attributes) -> Attributes {
    a.retain(|_, v| !v.is_null());
    a
}

/// Compact wire diff between two states, as pushed over the WebSocket:
/// `v` new value, `c` last_changed, `u` last_updated, `a` changed/added attributes,
/// `r` removed attribute keys. A full state is the diff against `None`.
pub fn diff(old: Option<&State>, new: &State) -> Value {
    let mut d = Map::new();
    match old {
        None => {
            d.insert("v".into(), new.value.clone());
            d.insert("a".into(), Value::Object(new.attributes.clone()));
            d.insert("c".into(), new.last_changed.into());
            d.insert("u".into(), new.last_updated.into());
        }
        Some(old) => {
            if old.value != new.value {
                d.insert("v".into(), new.value.clone());
            }
            if old.last_changed != new.last_changed {
                d.insert("c".into(), new.last_changed.into());
            }
            d.insert("u".into(), new.last_updated.into());
            let mut changed = Map::new();
            for (k, v) in &new.attributes {
                if old.attributes.get(k) != Some(v) {
                    changed.insert(k.clone(), v.clone());
                }
            }
            if !changed.is_empty() {
                d.insert("a".into(), Value::Object(changed));
            }
            let removed: Vec<Value> = old
                .attributes
                .keys()
                .filter(|k| !new.attributes.contains_key(*k))
                .map(|k| Value::String(k.clone()))
                .collect();
            if !removed.is_empty() {
                d.insert("r".into(), Value::Array(removed));
            }
        }
    }
    Value::Object(d)
}

/// Apply a wire diff to a state (used by tests and mirrors the client logic).
pub fn apply_diff(old: Option<&State>, d: &Value) -> State {
    let mut s = old.cloned().unwrap_or(State {
        value: Value::Null,
        attributes: Map::new(),
        last_changed: 0,
        last_updated: 0,
    });
    if let Some(v) = d.get("v") {
        s.value = v.clone();
    }
    if let Some(c) = d.get("c").and_then(Value::as_i64) {
        s.last_changed = c;
    }
    if let Some(u) = d.get("u").and_then(Value::as_i64) {
        s.last_updated = u;
    }
    if let Some(Value::Object(a)) = d.get("a") {
        for (k, v) in a {
            s.attributes.insert(k.clone(), v.clone());
        }
    }
    if let Some(Value::Array(r)) = d.get("r") {
        for k in r.iter().filter_map(Value::as_str) {
            s.attributes.remove(k);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn attrs(v: Value) -> Option<Attributes> {
        v.as_object().cloned()
    }

    #[test]
    fn set_emits_only_on_change() {
        let bus = Bus::new(16);
        let mut rx = bus.subscribe();
        let store = StateStore::new(bus);

        assert!(store.set("light.a", json!("on"), attrs(json!({"brightness": 10})), AttrMode::Replace).is_some());
        assert!(store.set("light.a", json!("on"), attrs(json!({"brightness": 10})), AttrMode::Replace).is_none());
        let c = store.set("light.a", json!("on"), attrs(json!({"brightness": 20})), AttrMode::Merge).unwrap();
        assert!(!c.value_changed());

        let mut n = 0;
        while rx.try_recv().is_ok() {
            n += 1;
        }
        assert_eq!(n, 2);
    }

    #[test]
    fn last_changed_tracks_value_only() {
        let store = StateStore::new(Bus::new(4));
        store.set("sensor.t", json!(20), None, AttrMode::Merge);
        let first = store.get("sensor.t").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        store.set("sensor.t", json!(20), attrs(json!({"battery": 90})), AttrMode::Merge);
        let second = store.get("sensor.t").unwrap();
        assert_eq!(first.last_changed, second.last_changed);
        assert!(second.last_updated > first.last_updated);
    }

    #[test]
    fn merge_null_deletes() {
        let store = StateStore::new(Bus::new(4));
        store.set("light.a", json!("on"), attrs(json!({"x": 1, "y": 2})), AttrMode::Replace);
        store.set("light.a", json!("on"), attrs(json!({"x": null, "z": 3})), AttrMode::Merge);
        assert_eq!(Value::Object(store.get("light.a").unwrap().attributes.clone()), json!({"y": 2, "z": 3}));
    }

    #[test]
    fn diff_roundtrip() {
        let store = StateStore::new(Bus::new(4));
        store.set("light.a", json!("off"), attrs(json!({"x": 1, "y": 2})), AttrMode::Replace);
        let a = store.get("light.a").unwrap();
        store.set("light.a", json!("on"), attrs(json!({"x": 5, "z": 1})), AttrMode::Replace);
        let b = store.get("light.a").unwrap();

        let d = diff(Some(&a), &b);
        assert_eq!(d["v"], json!("on"));
        assert_eq!(d["a"], json!({"x": 5, "z": 1}));
        assert_eq!(d["r"], json!(["y"]));
        assert_eq!(apply_diff(Some(&a), &d), *b);
        assert_eq!(apply_diff(None, &diff(None, &b)), *b);
    }
}
