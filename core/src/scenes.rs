//! Scenes: a saved target state for a set of entities, applied with optional transitions.

use std::collections::BTreeMap;
use std::sync::RwLock;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::db::Db;
use crate::model::{EntityKind, State};
use crate::services::{self, CallResult, Target};
use crate::state::{Event, RegistryKind};
use crate::util::{now_ms, slugify};
use crate::App;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SceneState {
    pub v: Value,
    #[serde(default)]
    pub a: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Scene {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// entity id -> target state
    pub entities: indexmap::IndexMap<String, SceneState>,
    #[serde(default)]
    pub created_at: i64,
}

/// The attributes worth restoring for each kind.
fn kept_attributes(kind: EntityKind, s: &State) -> Map<String, Value> {
    let keys: &[&str] = match kind {
        EntityKind::Light => match s.attributes.get("color_mode").and_then(Value::as_str) {
            Some("hs") => &["brightness", "hs", "color_mode"],
            Some("color_temp") => &["brightness", "color_temp_k", "color_mode"],
            _ => &["brightness"],
        },
        EntityKind::Cover => &["position"],
        EntityKind::Climate => &["temperature"],
        EntityKind::MediaPlayer => &["volume", "source"],
        _ => &[],
    };
    keys.iter().filter_map(|k| s.attributes.get(*k).map(|v| (k.to_string(), v.clone()))).collect()
}

/// Service calls that bring an entity to `target`.
pub fn calls_for(kind: EntityKind, caps: &Value, target: &SceneState, transition: Option<f64>) -> Vec<(&'static str, Value)> {
    let v = target.v.as_str().unwrap_or_default();
    let a = &target.a;
    let with_transition = |mut d: Value| {
        if let Some(t) = transition {
            d["transition"] = json!(t);
        }
        d
    };
    match kind {
        EntityKind::Light => {
            if v != "on" {
                return vec![("turn_off", with_transition(json!({})))];
            }
            let mut d = json!({});
            if let Some(b) = a.get("brightness") {
                d["brightness"] = b.clone();
            }
            match a.get("color_mode").and_then(Value::as_str) {
                Some("hs") => {
                    if let Some(hs) = a.get("hs") {
                        d["hs"] = hs.clone();
                    }
                }
                Some("color_temp") => {
                    if let Some(k) = a.get("color_temp_k") {
                        d["color_temp_k"] = k.clone();
                    }
                }
                _ => {}
            }
            vec![("turn_on", with_transition(d))]
        }
        EntityKind::Switch => vec![(if v == "on" { "turn_on" } else { "turn_off" }, json!({}))],
        EntityKind::MediaPlayer => {
            if v == "off" {
                return vec![("turn_off", json!({}))];
            }
            let mut out = vec![("turn_on", json!({}))];
            if let Some(vol) = a.get("volume") {
                out.push(("set_volume", json!({"volume": vol})));
            }
            if let Some(src) = a.get("source") {
                out.push(("select_source", json!({"source": src})));
            }
            out
        }
        EntityKind::Cover => match a.get("position") {
            Some(p) if caps.get("position").and_then(Value::as_bool) == Some(true) => vec![("set_position", json!({"position": p}))],
            _ => vec![(if v == "closed" { "close" } else { "open" }, json!({}))],
        },
        EntityKind::Lock => vec![(if v == "locked" { "lock" } else { "unlock" }, json!({}))],
        EntityKind::Climate => {
            let mut out = vec![("set_mode", json!({"mode": v}))];
            if let Some(t) = a.get("temperature") {
                if v != "off" {
                    out.push(("set_temperature", json!({"temperature": t})));
                }
            }
            out
        }
        _ => vec![],
    }
}

pub struct Scenes {
    db: Db,
    data: RwLock<BTreeMap<String, Scene>>,
}

impl Scenes {
    pub async fn load(db: Db) -> Result<Self> {
        let mut data = BTreeMap::new();
        for r in sqlx::query("SELECT id, name, icon, entities, created_at FROM scenes").fetch_all(&db).await? {
            let entities: String = r.get(3);
            let s = Scene {
                id: r.get(0),
                name: r.get(1),
                icon: r.get(2),
                entities: serde_json::from_str(&entities).unwrap_or_default(),
                created_at: r.get(4),
            };
            data.insert(s.id.clone(), s);
        }
        Ok(Self { db, data: RwLock::new(data) })
    }

    pub fn list(&self) -> Vec<Scene> {
        self.data.read().unwrap().values().cloned().collect()
    }

    pub fn get(&self, id: &str) -> Option<Scene> {
        self.data.read().unwrap().get(id).cloned()
    }

    /// Create (empty `id`) or replace a scene.
    pub async fn save(&self, app: &App, mut s: Scene) -> Result<Scene> {
        if s.name.trim().is_empty() {
            bail!("name must not be empty");
        }
        for id in s.entities.keys() {
            if app.registry.entity(id).is_none() {
                bail!("unknown entity {id}");
            }
        }
        if s.id.is_empty() {
            let base = slugify(&s.name);
            let d = self.data.read().unwrap();
            s.id = if d.contains_key(&base) { (2..).map(|n| format!("{base}_{n}")).find(|c| !d.contains_key(c)).unwrap() } else { base };
            s.created_at = now_ms();
        } else if let Some(old) = self.get(&s.id) {
            s.created_at = old.created_at;
        } else {
            bail!("no such scene");
        }
        sqlx::query(
            "INSERT INTO scenes (id, name, icon, entities, created_at) VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, icon = excluded.icon, entities = excluded.entities",
        )
        .bind(&s.id)
        .bind(&s.name)
        .bind(&s.icon)
        .bind(serde_json::to_string(&s.entities)?)
        .bind(s.created_at)
        .execute(&self.db)
        .await?;
        self.data.write().unwrap().insert(s.id.clone(), s.clone());
        app.bus.send(Event::Registry { kind: RegistryKind::Scene, id: s.id.clone(), removed: false });
        Ok(s)
    }

    pub async fn delete(&self, app: &App, id: &str) -> Result<bool> {
        let n = sqlx::query("DELETE FROM scenes WHERE id = ?").bind(id).execute(&self.db).await?.rows_affected();
        self.data.write().unwrap().remove(id);
        if n > 0 {
            app.bus.send(Event::Registry { kind: RegistryKind::Scene, id: id.to_string(), removed: true });
        }
        Ok(n > 0)
    }

    /// Capture the current state of the given entities as a new scene.
    pub async fn snapshot(&self, app: &App, name: &str, icon: Option<String>, entity_ids: &[String]) -> Result<Scene> {
        let mut entities = indexmap::IndexMap::new();
        for id in entity_ids {
            let Some(e) = app.registry.entity(id) else { bail!("unknown entity {id}") };
            let Some(s) = app.states.get(id) else { bail!("{id} has no state yet") };
            if e.kind.services().is_empty() {
                bail!("{id} can't be controlled, so it can't be in a scene");
            }
            entities.insert(id.clone(), SceneState { v: s.value.clone(), a: kept_attributes(e.kind, &s) });
        }
        self.save(app, Scene { id: String::new(), name: name.to_string(), icon, entities, created_at: 0 }).await
    }
}

/// Apply a scene: every entity in parallel, each entity's calls in order.
pub async fn apply(app: &App, id: &str, transition: Option<f64>) -> Result<Vec<CallResult>> {
    let Some(scene) = app.scenes.get(id) else { bail!("no such scene {id}") };
    let jobs = scene.entities.iter().map(|(eid, target)| async move {
        let Some(e) = app.registry.entity(eid) else {
            return CallResult { entity_id: eid.clone(), ok: false, error: Some("entity no longer exists".into()) };
        };
        for (service, data) in calls_for(e.kind, &e.capabilities, target, transition) {
            let t = Target { entity_id: vec![eid.clone()], area_id: vec![] };
            match services::call(app, e.kind.as_str(), service, &t, data).await {
                Ok(r) if r.iter().all(|x| x.ok) => {}
                Ok(r) => return r.into_iter().next().unwrap_or(CallResult { entity_id: eid.clone(), ok: false, error: None }),
                Err(err) => return CallResult { entity_id: eid.clone(), ok: false, error: Some(err.to_string()) },
            }
        }
        CallResult { entity_id: eid.clone(), ok: true, error: None }
    });
    Ok(futures_util::future::join_all(jobs).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_cover_calls() {
        let warm = SceneState { v: json!("on"), a: json!({"brightness": 90, "color_temp_k": 2400, "color_mode": "color_temp"}).as_object().unwrap().clone() };
        assert_eq!(calls_for(EntityKind::Light, &json!({}), &warm, Some(2.0)), vec![("turn_on", json!({"brightness": 90, "color_temp_k": 2400, "transition": 2.0}))]);
        let off = SceneState { v: json!("off"), a: Map::new() };
        assert_eq!(calls_for(EntityKind::Light, &json!({}), &off, None), vec![("turn_off", json!({}))]);
        let half = SceneState { v: json!("open"), a: json!({"position": 50}).as_object().unwrap().clone() };
        assert_eq!(calls_for(EntityKind::Cover, &json!({"position": true}), &half, None), vec![("set_position", json!({"position": 50}))]);
        assert_eq!(calls_for(EntityKind::Cover, &json!({}), &half, None), vec![("open", json!({}))]);
        let heat = SceneState { v: json!("heat"), a: json!({"temperature": 21}).as_object().unwrap().clone() };
        assert_eq!(calls_for(EntityKind::Climate, &json!({}), &heat, None).len(), 2);
    }
}
