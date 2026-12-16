//! Registry of floors, areas, devices and entities. Kept in memory, written through to SQLite.

use std::collections::{BTreeMap, HashSet};
use std::sync::RwLock;

use anyhow::{bail, Result};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use sqlx::Row;

use crate::db::Db;
use crate::model::{Area, Device, Entity, EntityKind, Floor};
use crate::state::{Bus, Event, RegistryKind};
use crate::util::{now_ms, slugify};

/// Distinguishes "field absent" (`None`) from "field set to null" (`Some(None)`).
pub fn double_option<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Device description as announced by an integration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeviceSpec {
    pub unique_id: String,
    pub name: String,
    #[serde(default)]
    pub manufacturer: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub sw_version: Option<String>,
    /// Area name suggested by the integration; used only when the device is new.
    #[serde(default)]
    pub suggested_area: Option<String>,
}

/// Entity description as announced by an integration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntitySpec {
    pub unique_id: String,
    pub kind: EntityKind,
    pub name: String,
    /// Preferred object id, e.g. "hallway_ceiling" -> "light.hallway_ceiling".
    #[serde(default)]
    pub object_id: Option<String>,
    #[serde(default)]
    pub device_unique_id: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub device_class: Option<String>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub capabilities: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EntityPatch {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub area_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    pub icon: Option<Option<String>>,
    pub hidden: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DevicePatch {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    pub area_id: Option<Option<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AreaInput {
    pub name: String,
    #[serde(default)]
    pub floor_id: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub sort: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct FloorInput {
    pub name: String,
    #[serde(default)]
    pub level: Option<i64>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Default)]
struct Data {
    floors: BTreeMap<String, Floor>,
    areas: BTreeMap<String, Area>,
    devices: BTreeMap<String, Device>,
    entities: BTreeMap<String, Entity>,
}

pub struct Registry {
    db: Db,
    bus: Bus,
    data: RwLock<Data>,
    // Serialises writers so id allocation and the DB write happen atomically.
    write: tokio::sync::Mutex<()>,
}

fn unique_id(base: String, taken: impl Fn(&str) -> bool) -> String {
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}_{n}")).find(|c| !taken(c)).unwrap()
}

impl Registry {
    pub async fn load(db: Db, bus: Bus) -> Result<Self> {
        let mut d = Data::default();
        for r in sqlx::query("SELECT id, name, level, icon FROM floors").fetch_all(&db).await? {
            let f = Floor { id: r.get(0), name: r.get(1), level: r.get(2), icon: r.get(3) };
            d.floors.insert(f.id.clone(), f);
        }
        for r in sqlx::query("SELECT id, name, floor_id, icon, sort FROM areas").fetch_all(&db).await? {
            let a = Area { id: r.get(0), name: r.get(1), floor_id: r.get(2), icon: r.get(3), sort: r.get(4) };
            d.areas.insert(a.id.clone(), a);
        }
        for r in sqlx::query(
            "SELECT id, integration, unique_id, name, manufacturer, model, sw_version, area_id, created_at FROM devices",
        )
        .fetch_all(&db)
        .await?
        {
            let dev = Device {
                id: r.get(0),
                integration: r.get(1),
                unique_id: r.get(2),
                name: r.get(3),
                manufacturer: r.get(4),
                model: r.get(5),
                sw_version: r.get(6),
                area_id: r.get(7),
                created_at: r.get(8),
            };
            d.devices.insert(dev.id.clone(), dev);
        }
        for r in sqlx::query(
            "SELECT id, integration, unique_id, device_id, area_id, kind, name, icon, device_class, unit, capabilities, hidden, created_at FROM entities",
        )
        .fetch_all(&db)
        .await?
        {
            let kind: String = r.get(5);
            let Some(kind) = EntityKind::parse(&kind) else {
                tracing::warn!(kind, "skipping entity with unknown kind");
                continue;
            };
            let caps: String = r.get(10);
            let e = Entity {
                id: r.get(0),
                integration: r.get(1),
                unique_id: r.get(2),
                device_id: r.get(3),
                area_id: r.get(4),
                kind,
                name: r.get(6),
                icon: r.get(7),
                device_class: r.get(8),
                unit: r.get(9),
                capabilities: serde_json::from_str(&caps).unwrap_or(Value::Null),
                hidden: r.get(11),
                created_at: r.get(12),
            };
            d.entities.insert(e.id.clone(), e);
        }
        Ok(Self { db, bus, data: RwLock::new(d), write: tokio::sync::Mutex::new(()) })
    }

    fn notify(&self, kind: RegistryKind, id: &str, removed: bool) {
        self.bus.send(Event::Registry { kind, id: id.to_string(), removed });
    }

    // ---- reads ----

    pub fn floors(&self) -> Vec<Floor> {
        let mut v: Vec<_> = self.data.read().unwrap().floors.values().cloned().collect();
        v.sort_by_key(|f| f.level);
        v
    }
    pub fn areas(&self) -> Vec<Area> {
        let mut v: Vec<_> = self.data.read().unwrap().areas.values().cloned().collect();
        v.sort_by(|a, b| a.sort.cmp(&b.sort).then_with(|| a.name.cmp(&b.name)));
        v
    }
    pub fn devices(&self) -> Vec<Device> {
        self.data.read().unwrap().devices.values().cloned().collect()
    }
    pub fn entities(&self) -> Vec<Entity> {
        self.data.read().unwrap().entities.values().cloned().collect()
    }
    pub fn entity(&self, id: &str) -> Option<Entity> {
        self.data.read().unwrap().entities.get(id).cloned()
    }
    pub fn device(&self, id: &str) -> Option<Device> {
        self.data.read().unwrap().devices.get(id).cloned()
    }
    pub fn area(&self, id: &str) -> Option<Area> {
        self.data.read().unwrap().areas.get(id).cloned()
    }
    pub fn floor(&self, id: &str) -> Option<Floor> {
        self.data.read().unwrap().floors.get(id).cloned()
    }

    pub fn entity_by_unique(&self, integration: &str, unique_id: &str) -> Option<Entity> {
        let d = self.data.read().unwrap();
        d.entities.values().find(|e| e.integration == integration && e.unique_id == unique_id).cloned()
    }

    /// The area an entity is in: its own, else its device's.
    pub fn entity_area(&self, e: &Entity) -> Option<String> {
        if e.area_id.is_some() {
            return e.area_id.clone();
        }
        let d = self.data.read().unwrap();
        e.device_id.as_ref().and_then(|id| d.devices.get(id)).and_then(|dev| dev.area_id.clone())
    }

    pub fn entities_in_area(&self, area_id: &str) -> Vec<Entity> {
        self.entities().into_iter().filter(|e| self.entity_area(e).as_deref() == Some(area_id)).collect()
    }

    // ---- floors & areas ----

    pub async fn create_floor(&self, input: FloorInput) -> Result<Floor> {
        let _w = self.write.lock().await;
        let id = {
            let d = self.data.read().unwrap();
            unique_id(slugify(&input.name), |c| d.floors.contains_key(c))
        };
        let f = Floor { id, name: input.name, level: input.level.unwrap_or(0), icon: input.icon };
        sqlx::query("INSERT INTO floors (id, name, level, icon) VALUES (?, ?, ?, ?)")
            .bind(&f.id)
            .bind(&f.name)
            .bind(f.level)
            .bind(&f.icon)
            .execute(&self.db)
            .await?;
        self.data.write().unwrap().floors.insert(f.id.clone(), f.clone());
        self.notify(RegistryKind::Floor, &f.id, false);
        Ok(f)
    }

    pub async fn update_floor(&self, id: &str, input: FloorInput) -> Result<Floor> {
        let _w = self.write.lock().await;
        let Some(mut f) = self.floor(id) else { bail!("no such floor") };
        f.name = input.name;
        if let Some(l) = input.level {
            f.level = l;
        }
        f.icon = input.icon.or(f.icon);
        sqlx::query("UPDATE floors SET name = ?, level = ?, icon = ? WHERE id = ?")
            .bind(&f.name)
            .bind(f.level)
            .bind(&f.icon)
            .bind(id)
            .execute(&self.db)
            .await?;
        self.data.write().unwrap().floors.insert(f.id.clone(), f.clone());
        self.notify(RegistryKind::Floor, id, false);
        Ok(f)
    }

    pub async fn delete_floor(&self, id: &str) -> Result<bool> {
        let _w = self.write.lock().await;
        let n = sqlx::query("DELETE FROM floors WHERE id = ?").bind(id).execute(&self.db).await?.rows_affected();
        let mut d = self.data.write().unwrap();
        d.floors.remove(id);
        for a in d.areas.values_mut().filter(|a| a.floor_id.as_deref() == Some(id)) {
            a.floor_id = None;
        }
        drop(d);
        if n > 0 {
            self.notify(RegistryKind::Floor, id, true);
        }
        Ok(n > 0)
    }

    pub async fn create_area(&self, input: AreaInput) -> Result<Area> {
        let _w = self.write.lock().await;
        if let Some(f) = &input.floor_id {
            if self.floor(f).is_none() {
                bail!("no such floor: {f}");
            }
        }
        let (id, sort) = {
            let d = self.data.read().unwrap();
            let id = unique_id(slugify(&input.name), |c| d.areas.contains_key(c));
            (id, d.areas.values().map(|a| a.sort + 1).max().unwrap_or(0))
        };
        let a = Area { id, name: input.name, floor_id: input.floor_id, icon: input.icon, sort: input.sort.unwrap_or(sort) };
        sqlx::query("INSERT INTO areas (id, name, floor_id, icon, sort) VALUES (?, ?, ?, ?, ?)")
            .bind(&a.id)
            .bind(&a.name)
            .bind(&a.floor_id)
            .bind(&a.icon)
            .bind(a.sort)
            .execute(&self.db)
            .await?;
        self.data.write().unwrap().areas.insert(a.id.clone(), a.clone());
        self.notify(RegistryKind::Area, &a.id, false);
        Ok(a)
    }

    pub async fn update_area(&self, id: &str, input: AreaInput) -> Result<Area> {
        let _w = self.write.lock().await;
        let Some(mut a) = self.area(id) else { bail!("no such area") };
        if let Some(f) = &input.floor_id {
            if self.floor(f).is_none() {
                bail!("no such floor: {f}");
            }
        }
        a.name = input.name;
        a.floor_id = input.floor_id;
        a.icon = input.icon;
        if let Some(s) = input.sort {
            a.sort = s;
        }
        sqlx::query("UPDATE areas SET name = ?, floor_id = ?, icon = ?, sort = ? WHERE id = ?")
            .bind(&a.name)
            .bind(&a.floor_id)
            .bind(&a.icon)
            .bind(a.sort)
            .bind(id)
            .execute(&self.db)
            .await?;
        self.data.write().unwrap().areas.insert(a.id.clone(), a.clone());
        self.notify(RegistryKind::Area, id, false);
        Ok(a)
    }

    pub async fn delete_area(&self, id: &str) -> Result<bool> {
        let _w = self.write.lock().await;
        let n = sqlx::query("DELETE FROM areas WHERE id = ?").bind(id).execute(&self.db).await?.rows_affected();
        let mut d = self.data.write().unwrap();
        d.areas.remove(id);
        for dev in d.devices.values_mut().filter(|x| x.area_id.as_deref() == Some(id)) {
            dev.area_id = None;
        }
        for e in d.entities.values_mut().filter(|x| x.area_id.as_deref() == Some(id)) {
            e.area_id = None;
        }
        drop(d);
        if n > 0 {
            self.notify(RegistryKind::Area, id, true);
        }
        Ok(n > 0)
    }

    /// Find an area by (case-insensitive) name, creating it if needed.
    pub async fn area_by_name(&self, name: &str) -> Result<Area> {
        let found = self.areas().into_iter().find(|a| a.name.eq_ignore_ascii_case(name.trim()));
        match found {
            Some(a) => Ok(a),
            None => self.create_area(AreaInput { name: name.trim().to_string(), ..Default::default() }).await,
        }
    }

    // ---- devices & entities (from integrations) ----

    pub async fn upsert_device(&self, integration: &str, spec: DeviceSpec) -> Result<Device> {
        let existing = {
            let d = self.data.read().unwrap();
            d.devices.values().find(|x| x.integration == integration && x.unique_id == spec.unique_id).cloned()
        };
        let suggested_area = match (&existing, &spec.suggested_area) {
            (None, Some(name)) if !name.trim().is_empty() => Some(self.area_by_name(name).await?.id),
            _ => None,
        };
        let _w = self.write.lock().await;
        let dev = match existing {
            Some(mut dev) => {
                let changed = dev.manufacturer != spec.manufacturer
                    || dev.model != spec.model
                    || dev.sw_version != spec.sw_version;
                if !changed {
                    return Ok(dev);
                }
                dev.manufacturer = spec.manufacturer;
                dev.model = spec.model;
                dev.sw_version = spec.sw_version;
                sqlx::query("UPDATE devices SET manufacturer = ?, model = ?, sw_version = ? WHERE id = ?")
                    .bind(&dev.manufacturer)
                    .bind(&dev.model)
                    .bind(&dev.sw_version)
                    .bind(&dev.id)
                    .execute(&self.db)
                    .await?;
                dev
            }
            None => {
                let id = {
                    let d = self.data.read().unwrap();
                    unique_id(slugify(&format!("{integration}_{}", spec.unique_id)), |c| d.devices.contains_key(c))
                };
                let dev = Device {
                    id,
                    integration: integration.to_string(),
                    unique_id: spec.unique_id,
                    name: spec.name,
                    manufacturer: spec.manufacturer,
                    model: spec.model,
                    sw_version: spec.sw_version,
                    area_id: suggested_area,
                    created_at: now_ms(),
                };
                sqlx::query(
                    "INSERT INTO devices (id, integration, unique_id, name, manufacturer, model, sw_version, area_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&dev.id)
                .bind(&dev.integration)
                .bind(&dev.unique_id)
                .bind(&dev.name)
                .bind(&dev.manufacturer)
                .bind(&dev.model)
                .bind(&dev.sw_version)
                .bind(&dev.area_id)
                .bind(dev.created_at)
                .execute(&self.db)
                .await?;
                dev
            }
        };
        self.data.write().unwrap().devices.insert(dev.id.clone(), dev.clone());
        self.notify(RegistryKind::Device, &dev.id, false);
        Ok(dev)
    }

    /// Register or refresh an entity. Technical fields (kind, capabilities, unit...)
    /// follow the integration; user-facing fields (name, area, icon, hidden) are
    /// only set on creation so user edits survive rediscovery.
    pub async fn upsert_entity(&self, integration: &str, spec: EntitySpec) -> Result<Entity> {
        let device_id = match &spec.device_unique_id {
            Some(u) => {
                let d = self.data.read().unwrap();
                d.devices.values().find(|x| x.integration == integration && &x.unique_id == u).map(|x| x.id.clone())
            }
            None => None,
        };
        let caps = if spec.capabilities.is_null() { Value::Object(Default::default()) } else { spec.capabilities };
        let _w = self.write.lock().await;
        let existing = self.entity_by_unique(integration, &spec.unique_id);
        let e = match existing {
            Some(mut e) => {
                let changed = e.kind != spec.kind
                    || e.capabilities != caps
                    || e.device_class != spec.device_class
                    || e.unit != spec.unit
                    || e.device_id != device_id;
                if !changed {
                    return Ok(e);
                }
                e.kind = spec.kind;
                e.capabilities = caps;
                e.device_class = spec.device_class;
                e.unit = spec.unit;
                e.device_id = device_id;
                sqlx::query("UPDATE entities SET kind = ?, capabilities = ?, device_class = ?, unit = ?, device_id = ? WHERE id = ?")
                    .bind(e.kind.as_str())
                    .bind(e.capabilities.to_string())
                    .bind(&e.device_class)
                    .bind(&e.unit)
                    .bind(&e.device_id)
                    .bind(&e.id)
                    .execute(&self.db)
                    .await?;
                e
            }
            None => {
                let id = {
                    let d = self.data.read().unwrap();
                    let object = slugify(spec.object_id.as_deref().unwrap_or(&spec.name));
                    unique_id(format!("{}.{}", spec.kind, object), |c| d.entities.contains_key(c))
                };
                let e = Entity {
                    id,
                    integration: integration.to_string(),
                    unique_id: spec.unique_id,
                    device_id,
                    area_id: None,
                    kind: spec.kind,
                    name: spec.name,
                    icon: spec.icon,
                    device_class: spec.device_class,
                    unit: spec.unit,
                    capabilities: caps,
                    hidden: false,
                    created_at: now_ms(),
                };
                sqlx::query(
                    "INSERT INTO entities (id, integration, unique_id, device_id, area_id, kind, name, icon, device_class, unit, capabilities, hidden, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&e.id)
                .bind(&e.integration)
                .bind(&e.unique_id)
                .bind(&e.device_id)
                .bind(&e.area_id)
                .bind(e.kind.as_str())
                .bind(&e.name)
                .bind(&e.icon)
                .bind(&e.device_class)
                .bind(&e.unit)
                .bind(e.capabilities.to_string())
                .bind(e.hidden)
                .bind(e.created_at)
                .execute(&self.db)
                .await?;
                e
            }
        };
        self.data.write().unwrap().entities.insert(e.id.clone(), e.clone());
        self.notify(RegistryKind::Entity, &e.id, false);
        Ok(e)
    }

    pub async fn update_entity(&self, id: &str, patch: EntityPatch) -> Result<Entity> {
        let _w = self.write.lock().await;
        let Some(mut e) = self.entity(id) else { bail!("no such entity") };
        if let Some(n) = patch.name {
            if n.trim().is_empty() {
                bail!("name must not be empty");
            }
            e.name = n.trim().to_string();
        }
        if let Some(a) = patch.area_id {
            if let Some(a) = &a {
                if self.area(a).is_none() {
                    bail!("no such area: {a}");
                }
            }
            e.area_id = a;
        }
        if let Some(i) = patch.icon {
            e.icon = i;
        }
        if let Some(h) = patch.hidden {
            e.hidden = h;
        }
        sqlx::query("UPDATE entities SET name = ?, area_id = ?, icon = ?, hidden = ? WHERE id = ?")
            .bind(&e.name)
            .bind(&e.area_id)
            .bind(&e.icon)
            .bind(e.hidden)
            .bind(id)
            .execute(&self.db)
            .await?;
        self.data.write().unwrap().entities.insert(e.id.clone(), e.clone());
        self.notify(RegistryKind::Entity, id, false);
        Ok(e)
    }

    pub async fn update_device(&self, id: &str, patch: DevicePatch) -> Result<Device> {
        let _w = self.write.lock().await;
        let Some(mut dev) = self.device(id) else { bail!("no such device") };
        if let Some(n) = patch.name {
            if n.trim().is_empty() {
                bail!("name must not be empty");
            }
            dev.name = n.trim().to_string();
        }
        if let Some(a) = patch.area_id {
            if let Some(a) = &a {
                if self.area(a).is_none() {
                    bail!("no such area: {a}");
                }
            }
            dev.area_id = a;
        }
        sqlx::query("UPDATE devices SET name = ?, area_id = ? WHERE id = ?")
            .bind(&dev.name)
            .bind(&dev.area_id)
            .bind(id)
            .execute(&self.db)
            .await?;
        self.data.write().unwrap().devices.insert(dev.id.clone(), dev.clone());
        self.notify(RegistryKind::Device, id, false);
        Ok(dev)
    }

    /// Remove an entity. Returns false if it didn't exist.
    pub async fn delete_entity(&self, id: &str) -> Result<bool> {
        let _w = self.write.lock().await;
        let n = sqlx::query("DELETE FROM entities WHERE id = ?").bind(id).execute(&self.db).await?.rows_affected();
        sqlx::query("DELETE FROM states WHERE entity_id = ?").bind(id).execute(&self.db).await?;
        self.data.write().unwrap().entities.remove(id);
        if n > 0 {
            self.notify(RegistryKind::Entity, id, true);
        }
        Ok(n > 0)
    }

    /// Remove a device and its entities. Returns the removed entity ids.
    pub async fn delete_device(&self, id: &str) -> Result<Vec<String>> {
        let _w = self.write.lock().await;
        sqlx::query("DELETE FROM devices WHERE id = ?").bind(id).execute(&self.db).await?;
        let removed: Vec<String> = {
            let mut d = self.data.write().unwrap();
            d.devices.remove(id);
            let ids: Vec<String> =
                d.entities.values().filter(|e| e.device_id.as_deref() == Some(id)).map(|e| e.id.clone()).collect();
            for e in &ids {
                d.entities.remove(e);
            }
            ids
        };
        for e in &removed {
            sqlx::query("DELETE FROM states WHERE entity_id = ?").bind(e).execute(&self.db).await?;
            self.notify(RegistryKind::Entity, e, true);
        }
        self.notify(RegistryKind::Device, id, true);
        Ok(removed)
    }

    pub fn entity_ids(&self) -> HashSet<String> {
        self.data.read().unwrap().entities.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use serde_json::json;

    async fn reg() -> Registry {
        Registry::load(db::open_memory().await.unwrap(), Bus::new(64)).await.unwrap()
    }

    fn light(uid: &str, name: &str) -> EntitySpec {
        EntitySpec {
            unique_id: uid.into(),
            kind: EntityKind::Light,
            name: name.into(),
            object_id: None,
            device_unique_id: Some("dev1".into()),
            icon: None,
            device_class: None,
            unit: None,
            capabilities: json!({"brightness": true}),
        }
    }

    #[tokio::test]
    async fn entity_ids_are_unique_and_stable() {
        let r = reg().await;
        r.upsert_device("demo", DeviceSpec { unique_id: "dev1".into(), name: "Lamp".into(), suggested_area: Some("Hallway".into()), ..Default::default() }).await.unwrap();
        let a = r.upsert_entity("demo", light("a", "Ceiling")).await.unwrap();
        let b = r.upsert_entity("demo", light("b", "Ceiling")).await.unwrap();
        assert_eq!(a.id, "light.ceiling");
        assert_eq!(b.id, "light.ceiling_2");
        // Rediscovery keeps the id and the user's name.
        r.update_entity(&a.id, EntityPatch { name: Some("Big lamp".into()), ..Default::default() }).await.unwrap();
        let again = r.upsert_entity("demo", light("a", "Ceiling")).await.unwrap();
        assert_eq!(again.id, a.id);
        assert_eq!(again.name, "Big lamp");
        // Area inherited from the device's suggested area.
        assert_eq!(r.entity_area(&again).as_deref(), Some("hallway"));
        assert_eq!(r.entities_in_area("hallway").len(), 2);
    }

    #[tokio::test]
    async fn registry_survives_reload() {
        let db = db::open_memory().await.unwrap();
        let r = Registry::load(db.clone(), Bus::new(8)).await.unwrap();
        let f = r.create_floor(FloorInput { name: "Ground".into(), ..Default::default() }).await.unwrap();
        r.create_area(AreaInput { name: "Kitchen".into(), floor_id: Some(f.id.clone()), ..Default::default() }).await.unwrap();
        r.upsert_entity("demo", light("x", "Spot")).await.unwrap();

        let r2 = Registry::load(db, Bus::new(8)).await.unwrap();
        assert_eq!(r2.areas()[0].floor_id.as_deref(), Some("ground"));
        assert_eq!(r2.entity("light.spot").unwrap().capabilities, json!({"brightness": true}));

        assert!(r2.delete_floor("ground").await.unwrap());
        assert_eq!(r2.area("kitchen").unwrap().floor_id, None);
    }

    #[test]
    fn patch_distinguishes_null_from_missing() {
        let p: EntityPatch = serde_json::from_value(json!({"area_id": null})).unwrap();
        assert_eq!(p.area_id, Some(None));
        let p: EntityPatch = serde_json::from_value(json!({})).unwrap();
        assert_eq!(p.area_id, None);
    }
}
